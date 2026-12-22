"""Runs env-probe for both engines under identical limits and writes env.tsv."""
import os
import re
import resource
import shutil
import subprocess
import sys
import tempfile
import time

work, results = sys.argv[1], sys.argv[2]
GB_KB = 1024 * 1024
THP = "/sys/kernel/mm/transparent_hugepage/enabled"
tsv = open(os.path.join(results, "env.tsv"), "w", encoding="utf-8")
log = open(os.path.join(results, "env_runs.log"), "w", encoding="utf-8")
# no new case after this; part.sh's `timeout` is the backstop
DEADLINE = time.monotonic() + 2400


def once(binary, engine, args, as_kb=None, memlock_kb=None, env=None, timeout=180):
    d = tempfile.mkdtemp(dir=work)
    e = dict(os.environ, PROBE_DIR=d, **(env or {}))

    def pre():
        # the kernel's out-of-memory killer takes the probe, not the CI agent
        with open("/proc/self/oom_score_adj", "w") as f:
            f.write("1000")
        # (inherited over exec) an abort must not dump GiBs of zero pages
        # into the runner's core handler
        try:
            with open("/proc/self/coredump_filter", "w") as f:
                f.write("0")
        except OSError:
            pass
        resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
        if as_kb is not None:
            resource.setrlimit(resource.RLIMIT_AS, (as_kb * 1024, as_kb * 1024))
        if memlock_kb is not None:
            v = resource.RLIM_INFINITY if memlock_kb < 0 else memlock_kb * 1024
            resource.setrlimit(resource.RLIMIT_MEMLOCK, (v, v))

    try:
        p = subprocess.run([os.path.join(work, "bin", binary), engine] + args, env=e, preexec_fn=pre,
                           capture_output=True, text=True, errors="replace", timeout=timeout)
        rc, out, err = p.returncode, p.stdout, p.stderr
    except subprocess.TimeoutExpired:
        rc, out, err = "timeout", "", ""
    except (OSError, subprocess.SubprocessError) as ex:
        rc, out, err = "spawn %s" % getattr(ex, "errno", "preexec"), "", str(ex)
    finally:
        shutil.rmtree(d, ignore_errors=True)
    errs = [x for x in err.splitlines() if not x.startswith("progress ")]
    prog = [x for x in err.splitlines() if x.startswith("progress ")]
    log.write("%s %s %s as_kb=%s memlock_kb=%s env=%s rc=%s\n%s%s\n" %
              (binary, engine, args, as_kb, memlock_kb, env, rc, out, "\n".join(prog[-1:] + errs[-6:])))
    log.flush()
    for line in out.splitlines():
        if line.startswith("RESULT "):
            status, _, metrics = line[7:].partition("\t")
            return status.replace(d, "$DIR"), metrics
    return ("died rc=%s" % rc,
            "last_%s %s" % (prog[-1].replace(" ", "=") if prog else "progress=0",
                            " | ".join(errs[-2:]).replace("\t", " ")[:300]))


def metric(metrics, key):
    m = re.search(r"(?:^| )%s=(-?\d+)" % key, metrics)
    return int(m.group(1)) if m else None


def case(name, args, binary="sys", check=None, **kw):
    """check: None, 'ms', 'peak_rss_mb', 'rss_mb', 'per_conn_kb' or 'committed_delta_mb'."""
    if not os.path.exists(os.path.join(work, "bin", binary)):
        log.write("skipped %s: no %s variant\n" % (name, binary))
        return
    if time.monotonic() > DEADLINE:
        log.write("skipped %s: out of time\n" % name)
        return
    o1 = once(binary, "orig", args, **kw)
    o2 = once(binary, "orig", args, **kw)
    x = once(binary, "ox", args, **kw)
    if o1[0] != o2[0] or o1[0].startswith("died"):
        # (an original that gave no result is no baseline, whatever ox did)
        verdict = "FLAKY"
    elif x[0] != o1[0]:
        verdict = "DIFF"
    else:
        verdict = "SAME"
        if check:
            a, b, c = (metric(r[1], check) for r in (o1, o2, x))
            if None not in (a, b, c):
                hi = max(a, b)
                slack = {"ms": 0, "peak_rss_mb": 100, "rss_mb": 100, "per_conn_kb": 500,
                         "committed_delta_mb": 500}[check]
                if c > 3 * hi + slack and (check != "ms" or min(a, b) >= 50):
                    verdict = "DIFF"
                    if check == "ms":
                        # a shared runner's timing: slow twice, or it is noise
                        y = once(binary, "ox", args, **kw)
                        d = metric(y[1], check)
                        if y[0] == x[0] and d is not None and d <= 3 * hi:
                            verdict = "FLAKY"
    line = "%s\t%s\t%s [%s]\t%s [%s]" % (verdict, name, o1[0], o1[1], x[0], x[1])
    tsv.write(line + "\n")
    tsv.flush()
    print(line, flush=True)


def sudo(*a, **kw):
    return subprocess.run(["sudo", "-n"] + list(a), capture_output=True, text=True, **kw)


# ---- default settings
case("default/open_200_memory", ["open", "200", "mem"], check="peak_rss_mb")
case("default/open_200_one_file", ["open", "200", "samefile"], check="peak_rss_mb")
case("default/open_200_files", ["open", "200", "files"], check="peak_rss_mb")
case("default/rss_per_connection_500", ["rss", "500"], check="per_conn_kb")
case("default/cycle_3000_memory", ["cycle", "3000", "mem"], check="ms")
case("default/cycle_3000_file", ["cycle", "3000", "file"], check="ms")
case("default/threads_8x300", ["threads", "8", "300"], check="ms")
case("default/threads_64x20", ["threads", "64", "20"], check="ms")
case("default/retain_blob_800MB", ["retain", "blob", "800000000"], check="rss_mb")
case("default/retain_rows_800MB", ["retain", "rows", "800"], check="rss_mb")
case("default/spawn_with_1", ["spawn", "1"])
case("default/spawn_with_8", ["spawn", "8"])
case("default/spawn_with_32", ["spawn", "32"])

# ---- a limit on the address space (ulimit -v, systemd LimitAS=)
for label, kb in (("128M", 128 * 1024), ("1G", GB_KB), ("4G", 4 * GB_KB), ("16G", 16 * GB_KB)):
    for n in (2, 10, 40):
        case("ulimit_v_%s/open_%d_memory" % (label, n), ["open", str(n), "mem"], as_kb=kb)
    case("ulimit_v_%s/open_40_one_file" % label, ["open", "40", "samefile"], as_kb=kb)
    case("ulimit_v_%s/open_40_files" % label, ["open", "40", "files"], as_kb=kb)
case("ulimit_v_1G/blob_300MB", ["blob", "0", "300000000"], as_kb=GB_KB)
case("ulimit_v_1G/rows_300MB", ["rows", "0", "300"], as_kb=GB_KB)
case("ulimit_v_2G/blob_700MB", ["blob", "0", "700000000"], as_kb=2 * GB_KB)
case("ulimit_v_4G/blob_300MB_with_3_open", ["blob", "3", "300000000"], as_kb=4 * GB_KB)
case("ulimit_v_16G/threads_8x50", ["threads", "8", "50"], as_kb=16 * GB_KB)
case("ulimit_v_4G/threads_8x50", ["threads", "8", "50"], as_kb=4 * GB_KB)

# ---- glibc's MALLOC_PERTURB_ (set by test runners such as meson)
perturb = {"MALLOC_PERTURB_": "165"}
case("perturb/open_1_memory", ["open", "1", "mem"], env=perturb, check="peak_rss_mb")
case("perturb/cycle_3_memory", ["cycle", "3", "mem"], env=perturb, check="peak_rss_mb")

# ---- the program's global allocator
for b in ("counting", "jemalloc", "mimalloc"):
    case("alloc_%s/open_1_memory" % b, ["open", "1", "mem"], binary=b, check="peak_rss_mb")
    case("alloc_%s/open_2_memory" % b, ["open", "2", "mem"], binary=b, check="peak_rss_mb")
    case("alloc_%s/cycle_10_memory" % b, ["cycle", "10", "mem"], binary=b, check="peak_rss_mb")
    case("alloc_%s/cycle_10_file" % b, ["cycle", "10", "file"], binary=b, check="peak_rss_mb")
for b in ("jemalloc", "mimalloc"):
    case("alloc_%s/open_6_memory" % b, ["open", "6", "mem"], binary=b, check="peak_rss_mb")

# ---- mlockall (real-time programs, programs that keep secrets out of swap)
pid = str(os.getpid())
r = sudo("prlimit", "--pid", pid, "--memlock=unlimited:unlimited")
if r.returncode == 0:
    lock = {"PROBE_MLOCKALL": "1"}
    case("mlockall_limit_1G/open_1_memory", ["open", "1", "mem"], env=lock, memlock_kb=GB_KB, check="peak_rss_mb")
    case("mlockall_limit_1G/open_20_memory", ["open", "20", "mem"], env=lock, memlock_kb=GB_KB)
    case("mlockall_limit_1G/blob_300MB", ["blob", "0", "300000000"], env=lock, memlock_kb=GB_KB)
    case("mlockall_unlimited/open_1_memory", ["open", "1", "mem"], env=lock, memlock_kb=-1, check="peak_rss_mb")
else:
    log.write("memlock not raised: %s\n" % r.stderr)

# ---- transparent huge pages
try:
    old_thp = re.search(r"\[(\w+)\]", open(THP).read()).group(1)
except (OSError, AttributeError):
    old_thp = None
for mode in ("always", "madvise") if old_thp else ():
    if sudo("tee", THP, input=mode + "\n").returncode == 0:
        case("thp_%s/rss_per_connection_500" % mode, ["rss", "500"], check="per_conn_kb")
        case("thp_%s/cycle_3000_memory" % mode, ["cycle", "3000", "mem"], check="ms")
if old_thp:
    sudo("tee", THP, input=old_thp + "\n")


# ---- strict overcommit accounting (database servers); last: it is system-wide
def meminfo(key):
    for line in open("/proc/meminfo"):
        if line.startswith(key + ":"):
            return int(line.split()[1])
    return 0


old_mode = open("/proc/sys/vm/overcommit_memory").read().strip()
ok = True
for ratio in (80, 100):
    ok = sudo("sysctl", "-w", "vm.overcommit_ratio=%d" % ratio).returncode == 0
    if meminfo("CommitLimit") - meminfo("Committed_AS") >= 12 * GB_KB:
        break
if ok and meminfo("CommitLimit") - meminfo("Committed_AS") > 2 * GB_KB:
    note = "CommitLimit_kb=%d Committed_AS_kb=%d" % (meminfo("CommitLimit"), meminfo("Committed_AS"))
    if sudo("sysctl", "-w", "vm.overcommit_memory=2").returncode == 0:
        try:
            log.write("strict overcommit: %s\n" % note)
            for n in (1, 3, 8, 64):
                case("overcommit_2/open_%d_memory" % n, ["open", str(n), "mem"], check="committed_delta_mb", timeout=30)
            case("overcommit_2/open_64_files", ["open", "64", "files"], timeout=30)
            case("overcommit_2/spawn_with_1", ["spawn", "1"], timeout=30)
            case("overcommit_2/spawn_with_3", ["spawn", "3"], timeout=30)
            case("overcommit_2/neighbor_6GB_beside_3", ["neighbor", "3", "6144"], timeout=30)
            case("overcommit_2/blob_600MB_with_8_open", ["blob", "8", "600000000"], timeout=30)
        finally:
            sudo("sysctl", "-w", "vm.overcommit_memory=" + old_mode)
    else:
        log.write("vm.overcommit_memory not set\n")
else:
    log.write("strict overcommit skipped: no headroom\n")
tsv.close()
