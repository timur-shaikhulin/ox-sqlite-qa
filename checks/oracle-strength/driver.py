#!/usr/bin/env python3
"""Run the oracles against every planted bug. Usage: driver.py QA_ROOT CHECK_DIR RESULTS_DIR

Everything happens in a scratch copy of the harness tree: the ox-sqlite source there
is rewritten by mutate.py, the harnesses are the repository's own, unchanged. Each
harness binary is built once (a `cargo` wrapper records and replays it) and run once
per mutant with QA_MUTANT=ID. A mutant is caught by an oracle when that oracle reports
something it did not report in either of two runs with no mutant active, the mutated
line was executed in that run, and a second run of the mutant reports something new too.
"""
import ast
import hashlib
import json
import os
import pathlib
import re
import shutil
import signal
import subprocess
import sys
import time

root, check_dir, results = (pathlib.Path(p).resolve() for p in sys.argv[1:4])
stage = json.loads((check_dir / "stage.json").read_text())
T0 = time.monotonic()
DEADLINE = T0 + stage.get("deadline_s", 15600)

base = pathlib.Path(os.environ.get("RUNNER_TEMP") or "/tmp") / "oracle-strength"
shutil.rmtree(base, ignore_errors=True)
H, SHIM, PREBUILT, CORPUS, RUNS = (base / n for n in ("h", "shim", "prebuilt", "slt-corpus", "runs"))
for d in (H, SHIM, PREBUILT, RUNS):
    d.mkdir(parents=True)


def log(msg):
    print("[%6.0fs] %s" % (time.monotonic() - T0, msg), flush=True)


# ---------------------------------------------------------------- harness tree
for name in ("ci", ".agents", "checks", "corpus", "regressions"):
    shutil.copytree(root / name, H / name, symlinks=True)
(H / "candidates").mkdir()
(H / "build").mkdir()
shutil.copytree(root / "build/orig", H / "build/orig", symlinks=True)
PRISTINE = root / "build/ox-src"
OXSRC = H / "build/ox-src"
S = H / ".agents/skills/ox-sqlite-qa/scripts"
catalog = check_dir / "mutants.json"
mutants = {m["id"]: m for m in json.loads(catalog.read_text())}
commit = subprocess.run(["git", "-C", str(PRISTINE), "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
log("ox-sqlite commit %s, %d mutants in the catalog" % (commit, len(mutants)))


# ---------------------------------------------------------------- plant and compile
def plant(dropped):
    shutil.rmtree(OXSRC, ignore_errors=True)
    shutil.copytree(PRISTINE, OXSRC, symlinks=True)
    out = subprocess.run(
        [sys.executable, "-I", str(check_dir / "mutate.py"), "apply", str(catalog), str(OXSRC),
         "--drop", ",".join(map(str, sorted(dropped)))], capture_output=True, text=True)
    at, bad = {}, {}
    for line in out.stdout.splitlines():
        f = line.split("\t")
        if f[0] == "AT":
            at[int(f[1])] = (f[2], int(f[3]))
        elif f[0] == "BAD":
            bad[int(f[1])] = "anchor: " + f[3]
    if out.returncode:
        sys.exit("mutate.py failed: " + out.stderr[-2000:])
    return at, bad


def function_span(path, line):
    lines = path.read_text().split("\n")
    i = line - 1
    while i >= 0 and not re.match(r"\s*(pub(\([^)]*\))?\s+)?fn\s", lines[i]):
        i -= 1
    if i < 0:
        return (line, line)
    indent = lines[i][: len(lines[i]) - len(lines[i].lstrip())]
    j = i + 1
    while j < len(lines) and lines[j].rstrip() != indent + "}":
        j += 1
    return (i + 1, j + 1)


dropped, why_dropped = set(), {}
for attempt in range(1, 13):
    at, bad = plant(dropped)
    why_dropped.update(bad)
    if attempt == 1 and len(at) < 0.9 * len(mutants):
        sys.exit("only %d of %d anchors match ox-sqlite %s: update mutants.json\n%s" % (len(at), len(mutants), commit, bad))
    log("build attempt %d with %d mutants" % (attempt, len(at)))
    b = subprocess.run([str(H / "ci/build_ox.sh"), str(OXSRC), str(H / "build/ox")], capture_output=True, text=True)
    if b.returncode == 0:
        break
    newly = {}
    for block in re.split(r"\n(?=(?:error|warning)(?:\[E\d+\])?:)", b.stderr):
        if not block.startswith("error"):
            continue
        head = block.split("\n", 1)[0]
        spots = [(p, int(n)) for p, n in re.findall(r"(?:-->|:::)\s+(\S+?):(\d+):\d+", block)]
        hit = {m for m, (rel, ln) in at.items() for p, n in spots if p.endswith(rel.split("/src/", 1)[1]) and n == ln}
        if not hit:  # the error points elsewhere in a function that holds a mutant
            for m, (rel, ln) in at.items():
                lo, hi = function_span(OXSRC / rel, ln)
                if any(p.endswith(rel.split("/src/", 1)[1]) and lo <= n <= hi for p, n in spots):
                    hit.add(m)
        for m in hit:
            newly.setdefault(m, head)
    if not newly:
        print(b.stderr[-8000:])
        sys.exit("the mutated source does not build and no mutant explains it")
    for m, head in sorted(newly.items()):
        log("  does not compile, dropped: %d (%s) %s" % (m, mutants[m]["function"], head[:160]))
    dropped |= set(newly)
    why_dropped.update(newly)
else:
    sys.exit("still not building after 12 attempts")

planted = sorted(at)
wanted = planted if stage.get("mutants", "all") == "all" else [m for m in stage["mutants"] if m in planted]
# one mutant of each area in turn, so that a run cut short has still sampled every area
areas = {}
for m in wanted:
    areas.setdefault(mutants[m]["module"], []).append(m)
order = []
while any(areas.values()):
    for q in areas.values():
        if q:
            order.append(q.pop(0))
log("%d mutants compile; %d will be run" % (len(planted), len(order)))

# ---------------------------------------------------------------- cargo and git wrappers
real_cargo = shutil.which("cargo")
real_git = shutil.which("git")
(SHIM / "cargo").write_text(r'''#!/usr/bin/env bash
# build once per (check, crate, flags); afterwards copy the saved binaries back
set -u
manifest= ; prev=
for a in "$@"; do [ "$prev" = --manifest-path ] && manifest=$a; prev=$a; done
[ "${1:-}" = build ] && [ -n "$manifest" ] && [ -n "${CARGO_TARGET_DIR:-}" ] || exec "$REAL_CARGO" "$@"
key="$QA_SHIM_CHECK-$(basename "$(dirname "$manifest")")-$(printf '%s' "${RUSTFLAGS:-}" | sha256sum | cut -c1-8)"
if [ -d "$PREBUILT/$key" ]; then
  mkdir -p "$CARGO_TARGET_DIR/release" && cp "$PREBUILT/$key"/* "$CARGO_TARGET_DIR/release/"
  exit $?
fi
"$REAL_CARGO" "$@" || exit $?
mkdir -p "$PREBUILT/$key"
find "$CARGO_TARGET_DIR/release" -maxdepth 1 -type f -executable -exec cp {} "$PREBUILT/$key/" \;
''')
(SHIM / "git").write_text(r'''#!/usr/bin/env bash
# the sqllogictest corpus is cloned once and then copied
case "${1:-} $*" in
  "clone "*gregrahn/sqllogictest*)
    dest=${!#}
    [ -d "$CORPUS_CACHE/.git" ] || "$REAL_GIT" clone -q --depth 1 https://github.com/gregrahn/sqllogictest.git "$CORPUS_CACHE" || exit $?
    exec cp -al "$CORPUS_CACHE" "$dest" ;;
esac
exec "$REAL_GIT" "$@"
''')
for f in SHIM.iterdir():
    f.chmod(0o755)

ENV = dict(os.environ)
ENV.update(REAL_CARGO=real_cargo, REAL_GIT=real_git, PREBUILT=str(PREBUILT), CORPUS_CACHE=str(CORPUS),
           PATH=str(SHIM) + os.pathsep + ENV["PATH"], ORIG_SQLITE3=str(H / "build/orig/sqlite3"),
           OX_SQLITE3=str(H / "build/ox/sqlite3"), ORIG_SQLITE3_SAN=os.environ.get("ORIG_SQLITE3_SAN", ""))
for k in ("GITHUB_STEP_SUMMARY", "QA_MUTANT", "QA_REACH"):
    ENV.pop(k, None)

PANIC = re.compile(r"panicked at|has overflowed its stack|SIGSEGV|SIGABRT|core dumped")


def clean_tmp(tmp):
    for line in pathlib.Path("/proc/mounts").read_text().splitlines():
        mp = line.split()[1]
        if mp.startswith(str(tmp)):
            subprocess.run(["sudo", "umount", "-l", mp], capture_output=True)
    subprocess.run(["chmod", "-R", "u+rwX", str(tmp)], capture_output=True)
    shutil.rmtree(tmp, ignore_errors=True)


def run(cmd, env, outfile, timeout, stop=None):
    """(exit code or 'timeout'/'stopped', seconds). The whole process group is killed at the end."""
    t = time.monotonic()
    with open(outfile, "wb") as out:
        p = subprocess.Popen(cmd, env=env, stdout=out, stderr=subprocess.STDOUT, start_new_session=True)
        rc = None
        while rc is None:
            try:
                rc = p.wait(timeout=1)
            except subprocess.TimeoutExpired:
                if time.monotonic() - t > timeout:
                    rc = "timeout"
                elif stop and stop():
                    rc = "stopped"
        try:
            os.killpg(p.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        p.wait()
    return rc, time.monotonic() - t


# ---------------------------------------------------------------- the oracles
# Each returns (signals, note): a signal is a string naming one thing the oracle
# reported; a mutant is caught when a signal appears that no baseline run had.
def rows(path):
    try:
        return [l.split("\t") for l in path.read_text(errors="replace").splitlines() if l]
    except OSError:
        return None


def suite(env, work, known):
    """regressions/, then the smoke scenario, then all of corpus/kept; stops at the first news."""
    cases = sorted((H / "regressions").glob("*.sql")) + [H / "corpus/kept/smoke.sql"]
    cases += [p for p in sorted((H / "corpus").rglob("*.sql")) if p.name != "smoke.sql"]
    signals = set()
    for sql in cases:
        seed = sql.with_suffix(".db")
        for tool in ("diff_run", "cross_check"):
            cmd = [str(S / (tool + ".sh")), str(sql)] + ([str(seed)] if seed.exists() else [])
            out = work / "case.log"
            # (no slowdown rule: the shared runner's timing noise would count as a catch)
            rc, _ = run(cmd, dict(env, TIMEOUT="20", PERF_RATIO="1000000"), out, 150)
            if rc in (0, 3):  # same, or the original disagrees with itself and ox was not run
                continue
            if rc == 2:
                signals.add("exit suite harness error on %s" % sql.relative_to(H))
                continue
            text = out.read_text(errors="replace")
            text = re.sub(r"time: original .*\n|/tmp\.\w+|\d+ ms", "", text)
            sig = "%s %s rc=%s %s" % (tool, sql.relative_to(H), rc, hex(hash_text(text)))
            signals.add(sig)
            if known is not None and sig not in known:
                return signals, sig + " | " + first_difference(text)
    return signals, ""


def hash_text(text):
    return int(hashlib.sha256(text.encode()).hexdigest()[:12], 16)


def first_difference(text):
    for l in text.splitlines():
        if l.startswith(("===", "+")) and not l.startswith("+++"):
            return l[:160]
    return text.strip().split("\n")[0][:160]


def finding_sig(log_file):
    """"sig ..." built from a finding's content; its file name depends on which thread got there first."""
    try:
        head = "\n".join(log_file.read_text(errors="replace").split("\n")[:6])
        fields = dict(re.findall(r"^(kind|sig)=(.*)$", head, re.M))
        group = re.search(r"(?:^|\s)group=(\S+)", head)
        sig = fields["sig"]
        if sig.startswith("("):  # fuzzcheck: (verdict, mode, first line)
            sig = " ".join(ast.literal_eval(sig))
        return "sig %s %s %s" % (group.group(1) if group else "", fields.get("kind", ""), sig)
    except (OSError, KeyError, ValueError, SyntaxError):
        return None  # not written completely yet


def finding_sigs(res):
    return {s for s in map(finding_sig, (res / "findings").glob("*.log")) if s}


def check_script(name, env, work, known, limit, watch_findings=False):
    res = work / "res"
    (res / "findings").mkdir(parents=True)
    env = dict(env, RESULTS_DIR=str(res), QA_SHIM_CHECK=name)

    def news():
        return watch_findings and known is not None and bool(finding_sigs(res) - known)

    rc, _ = run(["bash", str(H / "checks" / name / "run.sh")], env, work / "harness.log", limit, news)
    text = (work / "harness.log").read_text(errors="replace")
    return res, rc, finding_sigs(res) if watch_findings else set(), text


def outcome(res, rc, signals, text, expected):
    """Add signals for a harness that died, hung or did not write what it always writes."""
    if rc not in (0, "stopped"):
        signals.add("exit %s%s" % (rc, " with panic" if PANIC.search(text) else ""))
    if rc != "stopped":
        for f in expected:
            if not (res / f).exists():
                signals.add("missing " + f)
    return signals


def fuzzcheck(env, work, known, limit):
    res, rc, signals, text = check_script("fuzzcheck-corpus", env, work, known, limit, watch_findings=True)
    for r in rows(res / "findings.tsv") or []:  # group, verdict, mode, label, signature
        if r[0] != "group" and len(r) > 4 and r[1] != "FLAKY":
            signals.add("sig %s  %s %s %s" % (r[0], r[1], r[2], r[4]))
            signals.add("case " + " ".join(r[:5]))
    m = re.search(r"total_non_same=(\d+)", text)
    if m and int(m.group(1)) and not signals:
        signals.add("total_non_same")
    return outcome(res, rc, signals, text, ["summary.txt"]), ""


def sqllogictest(env, work, known, limit):
    res, rc, signals, text = check_script("sqllogictest", env, work, known, limit, watch_findings=True)
    for r in rows(res / "findings.tsv") or []:  # kind, group, file, line, signature
        if r[0] != "kind" and len(r) > 4:
            signals.add("sig %s %s %s" % (r[1], r[0], r[4]))
            signals.add("case " + " ".join(r[:5]))
    return outcome(res, rc, signals, text, ["summary.txt"]), ""


def tcl(env, work, known, limit):
    res, rc, _, text = check_script("tcl-suite", env, work, known, limit)
    signals = set()
    for r in rows(res / "tcl_files.tsv") or []:
        if r[1] in ("DIFF", "PANIC", "HANG", "HARNESS_ERR") and r[0] != "fuzz.test":
            signals.add("tcl %s %s %s" % (r[0], r[1], r[4]))
    return outcome(res, rc, signals, text, ["tcl_files.tsv"]), ""


def tsv_signals(res, name, col, ok, key):
    out = set()
    for r in (rows(res / name) or []):
        if len(r) > col and r[col] not in ok:
            out.add("%s %s %s" % (name, " ".join(r[i] for i in key if i < len(r)), r[col]))
    return out


def realistic(env, work, known, limit):
    res, rc, _, text = check_script("realistic-attack", env, work, known, limit)
    signals = tsv_signals(res, "api_diff.tsv", 2, ("SAME", "verdict"), (0, 1))
    signals |= tsv_signals(res, "rusqlite_app.tsv", 1, ("PASS", "status", "verdict"), (0,))
    signals |= tsv_signals(res, "sql_apps.tsv", 1, ("SAME", "verdict"), (0,))
    return outcome(res, rc, signals, text, ["api_diff.tsv", "rusqlite_app.tsv", "sql_apps.tsv"]), ""


def rust_specific(env, work, known, limit):
    res, rc, _, text = check_script("rust-specific", env, work, known, limit)
    signals = tsv_signals(res, "checked.tsv", 0, ("SAME",), (1,))
    signals |= tsv_signals(res, "tz.tsv", 0, ("SAME",), (1,))
    signals |= tsv_signals(res, "limits.tsv", 0, ("SAME", "SLOW"), (1, 2))
    signals |= tsv_signals(res, "fs.tsv", 0, ("SAME",), (1,))
    for l in (rows(res / "rusqlite_probe.txt") or []):
        if l[0].startswith(("FAIL ", "PANIC ")):
            signals.add("probe " + " ".join(l[0].split()[:2]))
    return outcome(res, rc, signals, text, ["checked.tsv", "rusqlite_probe.txt", "summary.txt"]), ""


def faults(env, work, known, limit):
    res, rc, _, text = check_script("faults-and-scale", env, work, known, limit)
    signals = set()
    for name, col in (("scale_1g.tsv", 1), ("scale_2g.tsv", 1), ("scale_4g.tsv", 1), ("oom_sweep.tsv", 10),
                      ("part2_sizes.tsv", 1), ("part4_diskfull.tsv", 1), ("part5_crash_wal_mmap.tsv", 1)):
        keys = {"oom_sweep.tsv": (0, 1), "part5_crash_wal_mmap.tsv": (0, 2)}.get(name, (0,))
        ok = ("SAME", "OK", "PASS", "verdict", "status", "result")
        if name.startswith("scale_"):
            ok += ("SKIP",)  # not enough free disk: nothing was tested
        signals |= tsv_signals(res, name, col, ok, keys)
    return outcome(res, rc, signals, text, ["python_summary.txt", "oom_sweep.tsv"]), ""


TIERS = {"suite": suite, "fuzzcheck": fuzzcheck, "sqllogictest": sqllogictest, "tcl": tcl,
         "realistic": realistic, "rust": rust_specific, "faults": faults}


def one(tier, mutant, known, limit, tag):
    work = RUNS / ("%s-%s-%s" % (tier, mutant, tag))
    tmp = work / "tmp"
    tmp.mkdir(parents=True)
    reach = work / "reach"  # created by the engine if the mutated line runs
    env = dict(ENV, TMPDIR=str(tmp), QA_MUTANT=str(mutant))
    if mutant:
        env["QA_REACH"] = str(reach)
    fn = TIERS[tier]
    signals, note = fn(env, work, known) if tier == "suite" else fn(env, work, known, limit)
    if tier != "suite":
        new = sorted(signals - (known if known is not None else set()))
        note = "; ".join(new[:3])[:300]
    tail = ""
    hl = work / "harness.log"
    if hl.exists():
        tail = "\n".join(hl.read_text(errors="replace").splitlines()[-30:])
    reached = reach.exists()
    if reached:
        (results / "reach" / str(mutant)).touch()
    subprocess.run(["pkill", "-9", "-f", str(work) + "/"], capture_output=True)
    clean_tmp(tmp)
    shutil.rmtree(work, ignore_errors=True)
    return signals, note, tail, reached


def harness_only(new):
    """Only says that the harness died, with neither a panic nor a hang to show for it."""
    return all(s.startswith(("missing ", "exit ")) and "panic" not in s and "timeout" not in s for s in new)


(results / "reach").mkdir(parents=True, exist_ok=True)
tiers = stage["tiers"]
ESTIMATE = {"suite": 20, "fuzzcheck": 180, "sqllogictest": 420, "tcl": 900, "realistic": 150, "rust": 200, "faults": 250}
caught, died, passed, notes = {}, {}, {m: [] for m in order}, []


def state_of(m):
    if m in why_dropped:
        return "dropped", why_dropped[m][:200]
    if m in caught:
        return caught[m]
    if m in died:
        return "harness died: " + died[m][0], died[m][1]
    if m in passed and set(passed[m]) >= set(tiers):
        return "survived", ""
    if passed.get(m):
        return "partly tested", "not tried by " + ",".join(t for t in tiers if t not in passed[m])
    return "not run", ""


def write_results():
    with open(results / "results.tsv", "w") as f:
        f.write("id\tarea\tfunction\tkind\treached\tstate\tpassed_oracles\tevidence\n")
        for m in sorted(mutants):
            d = mutants[m]
            state, ev = state_of(m)
            reached = "yes" if (results / "reach" / str(m)).exists() else "no"
            f.write("\t".join([str(m), d["module"], d["function"], d["kind"], reached, state,
                               ",".join(passed.get(m, [])), ev.replace("\t", " ").replace("\n", " ")]) + "\n")


def note_down(msg):
    notes.append(msg)
    log(msg)


for tier in tiers:
    alive = [m for m in order if m not in caught]
    if not alive:
        break
    if DEADLINE - time.monotonic() < 3 * ESTIMATE[tier]:
        note_down("deadline: oracle %s not run at all" % tier)
        continue
    log("=== oracle %s: two runs without a mutant, then %d mutants" % (tier, len(alive)))
    seen, replay, broken = set(), 0, []
    for tag in ("base1", "base2"):
        t = time.monotonic()
        signals, _, tail, _ = one(tier, 0, None, min(3600, max(60, DEADLINE - t)), tag)
        replay = time.monotonic() - t  # (base2 runs the saved binaries, as every mutant does)
        log("  %s: %.0f s, %d signals: %s" % (tag, replay, len(signals), sorted(signals)[:12]))
        broken = [s for s in signals if s.startswith(("missing ", "exit "))]
        if broken:
            print(tail)
            break
        seen |= signals
    if broken:
        note_down("oracle %s does not run cleanly without a mutant (%s): not used" % (tier, broken[:3]))
        continue
    limit, done = replay * 2 + 90, 0
    for m in alive:
        if time.monotonic() + replay + 60 > DEADLINE:
            note_down("deadline: %s ran on %d of %d mutants" % (tier, done, len(alive)))
            break
        t = time.monotonic()
        signals, note, tail, reached = one(tier, m, seen, limit, "m")
        done += 1
        new = signals - seen
        verdict = "passed"
        if new and not reached:
            # the mutated line never ran, so this is not the mutant's doing
            note_down("noise in %s while %d was active and never executed: %s" % (tier, m, sorted(new)[:2]))
            seen |= new
        elif new:
            signals2, note2, tail2, reached2 = one(tier, m, seen, limit, "again")
            new2 = signals2 - seen
            if not (new2 and reached2):
                note_down("not confirmed by a second run: %d in %s: %s" % (m, tier, note[:150]))
            elif harness_only(new) and harness_only(new2):
                verdict = "HARNESS DIED"
                died[m] = (tier, note)
                print(tail2)
            else:
                verdict = "CAUGHT"
                caught[m] = (tier, note2 or note)
        if verdict == "passed":
            passed[m].append(tier)
        log("  %d %s/%s: %s (%.0f s) %s" % (m, mutants[m]["module"], mutants[m]["function"],
                                           verdict, time.monotonic() - t, note[:200]))
        write_results()

write_results()
states = {m: state_of(m)[0] for m in order}
ran = [m for m in order if m in caught or m in died or passed[m]]
survivors = [m for m in order if states[m] == "survived"]
partly = [m for m in order if states[m] == "partly tested"]
dead = [m for m in order if states[m].startswith("harness died")]
not_run = [m for m in order if states[m] == "not run"]
judged = len(caught) + len(survivors)
with open(results / "report.md", "w") as f:
    f.write("# Oracle strength, raw result of this run\n\n")
    anchors = sum(w.startswith("anchor:") for w in why_dropped.values())
    f.write("ox-sqlite %s; catalog %d, anchor not found %d, do not compile %d, planted %d\n\n" %
            (commit, len(mutants), anchors, len(why_dropped) - anchors, len(planted)))
    f.write("oracles of this stage: %s (the slowdown rule is off)\n\n" % ", ".join(tiers))
    f.write("caught %d, survived all of them %d (of which never executed: %d), partly tested %d, "
            "harness died %d, not run %d\n\n" % (
                len(caught), len(survivors), sum(not (results / "reach" / str(m)).exists() for m in survivors),
                len(partly), len(dead), len(not_run)))
    f.write("catch rate among the %d fully judged: %d%%\n\n" % (judged, round(100 * len(caught) / max(judged, 1))))
    f.write("| oracle | caught first here |\n|---|---|\n")
    for tier in tiers:
        f.write("| %s | %d |\n" % (tier, sum(c[0] == tier for c in caught.values())))
    f.write("\n| area | caught | survived | survivors (id) | other (id: state) |\n|---|---|---|---|---|\n")
    for a in sorted({mutants[m]["module"] for m in order}):
        ids = [m for m in order if mutants[m]["module"] == a]
        f.write("| %s | %d | %d | %s | %s |\n" % (
            a, sum(m in caught for m in ids), sum(m in survivors for m in ids),
            " ".join(str(m) for m in ids if m in survivors),
            "; ".join("%d: %s" % (m, states[m]) for m in ids if m not in caught and m not in survivors)))
    f.write("\n" + "".join("- %s\n" % n for n in notes))
    f.write("\nsurvivors = %s\n" % json.dumps(survivors))
    f.write("partly tested = %s\n" % json.dumps(partly + dead))
    f.write("not run = %s\n" % json.dumps(not_run))
print((results / "report.md").read_text())
sys.exit(0 if ran else 1)
