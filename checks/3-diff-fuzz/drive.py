#!/usr/bin/env python3
"""Driver of check 3 (differential fuzzing). See README.md.

    python3 drive.py --results DIR

Round after round, until the budget: a source writes cases, every case goes through the
skill's diff_run.sh (unchanged), differences are clustered by signature, and at the end
one case of each cluster is shrunk with reduce.sh and matched against known.json. For a
difference that is only slowness, the slow statement is looked for first, by timing prefixes.

Needs ORIG_SQLITE3 and OX_SQLITE3 (ORIG_SQLITE3_SAN is used if present).
Optional overrides: FUZZ_PLAN, FUZZ_KNOWN, FUZZ_SOURCES_DIR, FUZZ_SOURCES (names, commas),
FUZZ_BUDGET_S, FUZZ_REDUCE_BUDGET_S, FUZZ_SEED, FUZZ_CASES, FUZZ_JOBS.

Exit: 0 the fuzzing ran (differences or not), 1 part of the harness failed (for example a
source did not generate, ran no case, is partly blind or mostly flaky), 2 the harness cannot
judge at all. A failure is listed at the top of summary.md and at the end of the output.

A source's "fail_on" in plan.json is a regex on what it prints: a match means it is blind.

Nothing happens at import time: generate(), run_case(), confirm(), signature() and
match_known() are usable by other scripts.
"""
import argparse
import collections
import concurrent.futures
import contextlib
import glob
import hashlib
import json
import os
import re
import resource
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SCRIPTS = os.path.join(ROOT, ".agents", "skills", "ox-sqlite-qa", "scripts")
DIFF_RUN = os.path.join(SCRIPTS, "diff_run.sh")
REDUCE = os.path.join(SCRIPTS, "reduce.sh")

TIMEOUT = 20            # seconds per shell run
MAX_CLUSTERS = 60       # clusters that are reduced
MAX_RUNS = 300          # reduce.sh runs per cluster
KEEP_MEMBERS = 4        # cases kept per cluster
SAMPLES = 3             # FLAKY / ERROR cases kept per source
STMT_SAMPLE = 25        # cases per round run once more on the original to count errors
STMT_SAMPLE_MAX = 1000  # per source
PERF_ROUND_S = 300      # serial reruns of slow cases, at most this long per round
PERF_ENOUGH = 5         # confirmed members after which a slow cluster needs no more reruns
PERF_FIND_S = 120       # looking for the slow statement, per cluster (half of its time at most)
NO_PERF = "1000000"     # PERF_RATIO while shrinking a functional difference
FILE_CAP = 256 << 20    # no file (a shell's output, a database) may grow larger: the disk is small
ROOMY_CAP = 2 << 30     # the same limit while one case runs alone (reruns and reduction of slow cases)
MEMORY_CAP_KB = 6 << 20 # address space of the original; the runners have 16 GB for everything
HEAVY_AT_ONCE = 2       # cases with very large values that run at the same time
LOW_MEMORY_MB = 4096    # less than this left on the machine: the largest process is killed
READ_CAP = 4 << 20      # bytes of a child's output that are read back into memory
DIFF_BODY_MAX = 38      # diff_run.sh prints 40 lines of a diff, 2 are file names: this many may be cut
BINARY_OUT = "Binary files orig/out and ox/out differ"
REPORT_LINES = 1300     # cluster details at the end of the log (run_suite.sh prints the last 1500)
FLAKY_MAX = 20          # percent of a source's cases; above it the source judges too little
ERRORED_WARN, ERRORED_MAX = 30, 80   # percent of a source's sampled statements that failed

# Builtin functions told apart in signatures (json*, fts and rtree helpers are matched by prefix)
FUNCTIONS = set("""abs changes char coalesce concat concat_ws format glob hex ifnull iif instr last_insert_rowid
length like likelihood likely lower ltrim max min nullif octet_length printf quote replace round rtrim sign
soundex sqlite_offset substr substring total_changes trim typeof unhex unicode unlikely upper zeroblob unistr
unistr_quote cast date time datetime julianday unixepoch strftime timediff avg count group_concat string_agg
sum total median percentile percentile_cont percentile_disc row_number rank dense_rank percent_rank cume_dist
ntile lag lead first_value last_value nth_value acos acosh asin asinh atan atan2 atanh ceil ceiling cos cosh
degrees exp floor ln log log10 log2 mod pi pow power radians sin sinh sqrt tan tanh trunc highlight snippet
bm25 offsets matchinfo optimize""".split())


# ---------------------------------------------------------------- generating and judging

def shells_from_env():
    """{'orig':, 'ox':, 'san':} as absolute paths (diff_run.sh changes directory)."""
    out = {}
    for key, var in (("orig", "ORIG_SQLITE3"), ("ox", "OX_SQLITE3"), ("san", "ORIG_SQLITE3_SAN")):
        value = os.environ.get(var) or ""
        out[key] = os.path.abspath(value) if value else ""
    return out


class Drain(threading.Thread):
    """Reads a pipe to its end, keeping only the first and the last READ_CAP / 2 bytes.

    (A pipe, not a file: FILE_CAP must not stop diff_run.sh from printing a long diff.)"""

    def __init__(self, pipe):
        super().__init__(daemon=True)
        self.pipe, self.head, self.tail, self.cut = pipe, bytearray(), bytearray(), 0
        self.start()

    def run(self):
        half = READ_CAP // 2
        for chunk in iter(lambda: self.pipe.read1(1 << 16), b""):
            room = half - len(self.head)
            self.head += chunk[:room]
            self.tail += chunk[room:]
            if len(self.tail) > 2 * half:
                self.cut += len(self.tail) - half
                del self.tail[:-half]

    def value(self):
        extra = max(0, len(self.tail) - READ_CAP // 2)
        cut = self.cut + extra
        mark = b"\n...[%d bytes cut]...\n" % cut if cut else b""
        return bytes(self.head) + mark + bytes(self.tail[extra:])


# A write over the file limit fails with an error the engine reports (EFBIG) instead of killing it
# (SIGXFSZ): the case goes on, and no core dump of ox-sqlite's address space is timed as slowness.
NO_KILL = ["bash", "-c", "trap '' XFSZ; exec \"$@\"", "bash"]


def run_group(cmd, timeout, env=None, cwd=None, stdin_path=None, session=None):
    """Run cmd in its own process group. Returns (rc or None on timeout, stdout, stderr).

    Only the first and last part of each output is kept, so that a runaway case cannot
    exhaust memory. The id of the command's session is appended to the list `session`."""
    stdin = open(stdin_path, "rb") if stdin_path else subprocess.DEVNULL
    try:
        p = subprocess.Popen(NO_KILL + cmd, stdin=stdin, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                             env=env, cwd=cwd, start_new_session=True)
        if session is not None:
            session.append(p.pid)
        readers = [Drain(p.stdout), Drain(p.stderr)]
        try:
            rc = p.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            rc = None
            for sig in (signal.SIGTERM, signal.SIGKILL):
                try:
                    os.killpg(p.pid, sig)
                except OSError:
                    pass
                try:
                    p.wait(timeout=30)
                    break
                except subprocess.TimeoutExpired:
                    continue
        for r, pipe in zip(readers, (p.stdout, p.stderr)):
            r.join(timeout=30)
            if not r.is_alive():
                pipe.close()
        return rc, readers[0].value(), readers[1].value()
    finally:
        if stdin_path:
            stdin.close()


# Cases with values of many megabytes (regressions/ has some that need 2.5 GB, and a mutation can
# ask for a hundred times that): a few run at once, and the original gets no more than MEMORY_CAP_KB
# of address space. ox-sqlite gets no such limit: it never uses more than 4 GiB, but it asks how much
# address space there is and takes less memory when that is under 8 GiB. A limit makes it fail where
# it does not fail for a user.
def capped_original(orig, folder):
    """A script in `folder` that runs the original shell with the limit."""
    path = os.path.join(folder, "sqlite3-capped")
    with open(path, "w") as f:
        f.write("#!/bin/bash\nulimit -v %d || exit 2\nexec %s \"$@\"\n" % (MEMORY_CAP_KB, shlex.quote(orig)))
    os.chmod(path, 0o755)
    return path


HEAVY = re.compile(r"(?i)\b(zeroblob|randomblob|printf|format)\s*\([^)]*[0-9]{7}")
heavy_slots = threading.BoundedSemaphore(HEAVY_AT_ONCE)


class Turns:
    """Many may work at the same time, or one alone."""

    def __init__(self):
        self.cond, self.running, self.waiting = threading.Condition(), 0, 0

    @contextlib.contextmanager
    def shared(self):
        with self.cond:
            self.cond.wait_for(lambda: self.running >= 0 and not self.waiting)
            self.running += 1
        try:
            yield
        finally:
            with self.cond:
                self.running -= 1
                self.cond.notify_all()

    @contextlib.contextmanager
    def alone(self):
        with self.cond:
            self.waiting += 1
            self.cond.wait_for(lambda: self.running == 0)
            self.waiting -= 1
            self.running = -1
        try:
            yield
        finally:
            with self.cond:
                self.running = 0
                self.cond.notify_all()


turns = Turns()


def processes():
    """[(MB in memory, pid, session, command)] of this user's processes, the largest first."""
    out = []
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            if os.stat("/proc/" + pid).st_uid != os.getuid():
                continue
            with open("/proc/%s/stat" % pid) as f:
                stat = f.read().rsplit(")", 1)[1].split()
            with open("/proc/%s/cmdline" % pid, "rb") as f:
                cmd = f.read(400).replace(b"\0", b" ").decode("utf-8", "replace").strip()
            out.append((int(stat[21]) * os.sysconf("SC_PAGE_SIZE") >> 20, int(pid), int(stat[3]), cmd))
        except (OSError, IndexError, ValueError):
            continue  # it has just ended
    return sorted(out, reverse=True)


class MemoryGuard(threading.Thread):
    """Kills the largest process that this driver started when the machine runs out of memory.

    Without it the whole runner dies, and the log with it."""

    def __init__(self):
        super().__init__(daemon=True)
        self.least, self.kills, self.killed = 1 << 40, 0, set()

    @staticmethod
    def available():
        with open("/proc/meminfo") as f:
            return int(re.search(r"MemAvailable:\s+(\d+)", f.read()).group(1)) >> 10

    def run(self):
        own = os.getsid(0)
        while True:
            left = self.available()
            self.least = min(self.least, left)
            if left < LOW_MEMORY_MB:
                top = processes()
                print("low memory: %d MB left; largest processes: %s" % (
                    left, "; ".join("%d MB pid %d %s" % (mb, pid, cmd[:160] if sid in sessions else
                                                      os.path.basename(cmd.split(" ")[0]))
                                    for mb, pid, sid, cmd in top[:6])))
                # (everything run_group() starts has a session of its own)
                for mb, pid, sid, _ in top:
                    if sid in sessions and sid != own:
                        self.killed.add(sid)
                        self.kills += 1
                        print("low memory: killed pid %d (%d MB)" % (pid, mb))
                        try:
                            os.kill(pid, signal.SIGKILL)
                        except OSError:
                            pass
                        time.sleep(1)  # its memory takes a moment to come back
                        break
            time.sleep(0.05)


sessions = set()  # of the commands that the guard may kill


class Started(list):
    """For run_group(): notes the session of the command here and in `sessions`."""

    def append(self, sid):
        sessions.add(sid)
        super().append(sid)


guard = MemoryGuard()


def run_shells(cmd, timeout, case, **kw):
    """run_group() for commands that run the shells on `case`.

    They wait for their turn if the case is heavy. If the guard had to kill
    a process of the command, it is run again with no other case beside it. If that is not enough
    either, the return code is None and the error output says so: this is no result."""
    def once():
        started = Started()
        out = run_group(cmd, timeout, session=started, **kw)
        sessions.difference_update(started)
        return out, any(sid in guard.killed for sid in started)

    if HEAVY.search(text_of(case)):
        with heavy_slots, turns.shared():  # (the time limit starts after the wait)
            out, killed = once()
    else:
        with turns.shared():
            out, killed = once()
    if killed:
        print("low memory: %s runs again alone" % os.path.basename(case))
        with turns.alone():
            out, killed = once()
        if killed:
            print("low memory: %s is not judged:\n%s" % (os.path.basename(case), clip(text_of(case), 40)))
            return None, out[1], out[2] + b"\ndriver: killed, the machine ran out of memory\n"
    return out


def text_of(path, limit=4_000_000):
    try:
        with open(path, "rb") as f:
            return f.read(limit).decode("utf-8", "replace")
    except OSError:
        return ""


def clip(text, lines, width=300):
    """At most `lines` lines of at most `width` characters; says what was cut."""
    all_lines = text.split("\n")
    if all_lines and all_lines[-1] == "":
        all_lines.pop()
    out = [l if len(l) <= width else l[:width] + " ...[%d chars]" % len(l) for l in all_lines]
    if len(out) > lines:
        head = max(1, lines * 2 // 3)
        tail = max(0, lines - head - 1)
        out = out[:head] + ["...[%d lines cut]" % (len(out) - head - tail)] + (out[-tail:] if tail else [])
    return "\n".join(out)


def generate(source_path, seed, count, outdir, env=None, timeout=900, messages=None):
    """Run a source. Returns (case files, None) or ([], reason).

    What the source printed is appended to the list `messages`."""
    os.makedirs(outdir, exist_ok=True)
    cmd = [sys.executable, os.path.abspath(source_path), "--seed", str(seed),
           "--count", str(count), "--out", os.path.abspath(outdir)]
    rc, out, err = run_group(cmd, timeout, env=env, cwd=os.path.dirname(os.path.abspath(source_path)), session=Started())
    cases = sorted(p for p in glob.glob(os.path.join(glob.escape(outdir), "*.sql"))
                   if not p.endswith(".base.sql"))
    if messages is not None:
        messages.append((out + err).decode("utf-8", "replace")[-4000:].strip())
    tail = clip((out + err).decode("utf-8", "replace")[-4000:], 20)
    if rc != 0:
        return [], ("timed out after %ds" % timeout if rc is None else "exit %d" % rc) + "\n" + tail
    if not cases:
        return [], "exit 0 but no case written\n" + tail
    return cases, None


def apply_patch(db, patch):
    with open(patch, encoding="ascii") as f:
        lines = f.read().split("\n")
    with open(db, "r+b") as out:
        for line in lines:
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            offset, data = line.split(None, 1)
            out.seek(int(offset, 16) if offset.lower().startswith("0x") else int(offset, 10))
            out.write(bytes.fromhex(data.replace(" ", "")))


def build_seed(case, orig, timeout=60):
    """CASE.db from CASE.base.sql (+ CASE.patch). Returns (path or None, error or None)."""
    stem = case[:-4]
    base, patch, db = stem + ".base.sql", stem + ".patch", stem + ".db"
    if os.path.exists(base):
        with tempfile.TemporaryDirectory() as d:
            rc, _, _ = run_group([orig, "-batch", "test.db"], timeout, cwd=d, stdin_path=base,
                                 session=Started())
            made = os.path.join(d, "test.db")
            if rc not in (0, 1) or not os.path.exists(made):
                return None, "building the seed failed (rc %s, test.db %s)" % (
                    rc, "written" if os.path.exists(made) else "missing")
            if os.path.exists(patch):
                try:
                    apply_patch(made, patch)
                except (OSError, ValueError) as e:
                    return None, "bad patch: %s" % e
            shutil.copyfile(made, db)
        return db, None
    if os.path.exists(patch):
        return None, "CASE.patch without CASE.base.sql"
    return (db if os.path.exists(db) else None), None


Result = collections.namedtuple("Result", "status log seed orig_ms ox_ms secs")


def run_diff(case, seed, shells, timeout=TIMEOUT, perf_ratio=None):
    """diff_run.sh on one case. Returns a Result."""
    env = dict(os.environ, ORIG_SQLITE3=shells["orig"], OX_SQLITE3=shells["ox"], TIMEOUT=str(timeout))
    env.pop("KEEP", None)
    if perf_ratio:
        env["PERF_RATIO"] = perf_ratio
    cmd = ["bash", DIFF_RUN, case] + ([seed] if seed else [])
    start = time.time()
    rc, out, err = run_shells(cmd, timeout * 3 + 60, case, env=env)
    secs = time.time() - start
    log = (out + err).decode("utf-8", "replace")
    if len(log) > 100_000:  # diff_run.sh cuts the number of lines, not their length
        log = "\n".join(l[:4000] for l in log.split("\n"))
    status = {0: "SAME", 1: "DIFF", 3: "FLAKY"}.get(rc, "ERROR")
    if rc is None:
        log += "\ndriver: diff_run.sh did not finish in time\n"
    m = re.search(r"^time: original (\d+) ms, ox-sqlite (\d+) ms", log, re.M)
    return Result(status, log, seed, int(m.group(1)) if m else 0, int(m.group(2)) if m else 0, secs)


def run_case(case, shells=None, timeout=TIMEOUT, perf_ratio=None):
    """Build the seed if the case has one, then compare the two engines."""
    shells = shells or shells_from_env()
    seed, error = build_seed(case, shells["orig"])
    if error:
        return Result("ERROR", error + "\n", None, 0, 0, 0.0)
    return run_diff(case, seed, shells, timeout, perf_ratio)


def parse_log(log):
    """{'rc'|'out'|'err'|'files': diff body lines, 'perf': []} of a diff_run.sh log."""
    sections, current, skip = {}, None, 0
    for line in log.split("\n"):
        m = re.match(r"=== (rc|out|err|files) differs \(orig vs ox\)$", line)
        if m:
            current, skip = sections.setdefault(m.group(1), []), 2
        elif line.startswith("=== performance:"):
            sections["perf"], current = [], None
        elif line in ("DIFF", "SAME"):
            current = None
        elif current is not None:
            if skip and (line.startswith("--- ") or line.startswith("+++ ")):
                skip -= 1
            else:
                current.append(line)
    return sections


def changed_lines(log):
    """{kind: the '-' and '+' lines of its diff}, or None if the log may not show all of them."""
    out = {}
    for kind, body in parse_log(log).items():
        if kind == "perf":
            continue
        if len(body) >= DIFF_BODY_MAX or any(l.startswith(("...[", "Binary files ")) for l in body):
            return None
        out[kind] = [l for l in body if l[:1] in ("-", "+")]
    return out


def run_engine(shell, script, seed, timeout=TIMEOUT):
    """One engine on one script, in a fresh folder. Returns (stdout, stderr, milliseconds)."""
    with tempfile.TemporaryDirectory() as d:
        if seed:
            shutil.copyfile(seed, os.path.join(d, "test.db"))
        start = time.time()
        _, out, err = run_shells(["timeout", str(timeout), shell, "-batch", "test.db"],
                                 timeout + 30, script, cwd=d, stdin_path=script)
        return out, err, int(1000 * (time.time() - start))


def readable(case, seed, log, shells, timeout=TIMEOUT):
    """The log with a binary difference of stdout written out line by line (diff -a).

    diff_run.sh only says that binary outputs differ. Unchanged if that cannot be done whole."""
    mark = "\n%s\n" % BINARY_OUT
    if mark not in log:
        return log
    with tempfile.TemporaryDirectory() as d:
        paths = []
        for key in ("orig", "ox"):
            out = run_engine(shells[key], case, seed, timeout)[0]
            if b"bytes cut]..." in out:
                return log
            paths.append(os.path.join(d, key))
            with open(paths[-1], "wb") as f:
                f.write(out)
        rc, diff, _ = run_group(["diff", "-a", "-u", "--label", "orig/out", "--label", "ox/out"] + paths, 60)
    if rc != 1:
        return log
    return log.replace(mark, "\n%s\n" % diff.decode("utf-8", "replace").rstrip("\n"), 1)


def slow_statement(case, seed, shells, budget, timeout=TIMEOUT):
    """Bisection over the case's prefixes, each timed once per engine, for where ox-sqlite loses its time.

    Finds the line at which half of the extra time of the whole case is reached: a statement
    that alone costs more than half of it is found exactly. Stops when `budget` seconds have
    passed (one prefix may overrun it). Returns a dict, or None if ox-sqlite was not slower."""
    with open(case, "rb") as f:
        lines = f.read().splitlines(True)
    if not lines:
        return None
    deadline = time.time() + budget
    times = {0: (0, 0)}
    with tempfile.TemporaryDirectory() as d:
        part = os.path.join(d, "prefix.sql")

        def extra(n):
            with open(part, "wb") as f:
                f.write(b"".join(lines[:n]))
            times[n] = tuple(run_engine(shells[k], part, seed, timeout)[2] for k in ("orig", "ox"))
            return times[n][1] - times[n][0]

        whole = extra(len(lines))
        if whole <= 0:
            return None
        lo, hi = 0, len(lines)
        while hi - lo > 1 and time.time() < deadline:
            mid = (lo + hi) // 2
            if extra(mid) >= whole / 2:
                hi = mid
            else:
                lo = mid
    before, upto = times[lo], times[hi]
    own = (max(0, upto[0] - before[0]), upto[1] - before[1])
    return {"line": hi, "lo": lo, "lines": len(lines), "done": hi - lo == 1, "own": own,
            "single": hi - lo == 1 and own[1] - own[0] >= whole / 2,
            "before": before, "upto": upto, "whole": times[len(lines)], "sql": lines[:hi]}


def describe_slow(s):
    """slow_statement()'s result in words, with the timings of both engines."""
    def both(t):
        return "original %d ms, ox-sqlite %d ms" % t

    text = s["sql"][-1].decode("utf-8", "replace").rstrip("\r\n")
    text = text if len(text) <= 300 else text[:300] + " ...[%d chars]" % len(text)
    whole = "whole case: %s" % both(s["whole"])
    if s["single"]:
        head = "slow statement, line %d of %d: %s (lines before it: %s; %s)" % (
            s["line"], s["lines"], both(s["own"]), both(s["before"]), whole)
    elif s["done"]:
        head = "no single slow statement: half of the extra time is reached at line %d of %d (up to it: %s; %s)" % (
            s["line"], s["lines"], both(s["upto"]), whole)
    else:
        head = "slow part between lines %d and %d of %d, out of time (up to %d: %s; up to %d: %s; %s)" % (
            s["lo"] + 1, s["line"], s["lines"], s["lo"], both(s["before"]), s["line"], both(s["upto"]), whole)
    return head + "\n" + text if s["done"] else head


@contextlib.contextmanager
def roomy():
    """ROOMY_CAP instead of FILE_CAP for the children started inside. Only while nothing runs in parallel.

    A write over the limit fails (see NO_KILL), so a case that needs large files is judged with room."""
    soft, hard = resource.getrlimit(resource.RLIMIT_FSIZE)
    cap = ROOMY_CAP if hard == resource.RLIM_INFINITY else min(hard, ROOMY_CAP)
    if soft != resource.RLIM_INFINITY and soft < cap:
        resource.setrlimit(resource.RLIMIT_FSIZE, (cap, hard))
    try:
        yield
    finally:
        resource.setrlimit(resource.RLIMIT_FSIZE, (soft, hard))


FILE_ERRORS = re.compile(r"disk I/O error \(778\)|database or disk is full")


def hit_file_cap(result):
    """One engine only reported a failed write, which the file limit can cause."""
    return any(l[:1] in "+-" and FILE_ERRORS.search(l) for l in parse_log(result.log).get("err", []))


def timed_out(result):
    """The kind of time limit a DIFF ran into: 'ox', 'orig', 'both' or None."""
    rc = parse_log(result.log).get("rc", [])
    if "+124" in rc:
        return "ox"
    if "-124" in rc:
        return "orig"
    return "both" if result.orig_ms >= TIMEOUT * 1000 else None


def load_sensitive(result):
    """A difference that the parallel run alone can cause: only slowness, a time or a file limit."""
    if result.status != "DIFF":
        return False
    return set(parse_log(result.log)) == {"perf"} or timed_out(result) is not None or hit_file_cap(result)


def confirm(case, result, shells, timeout=TIMEOUT):
    """Two serial reruns of a load-sensitive difference, with the larger file limit.

    Returns (status, result): DIFF only if both reruns differ, SAME if one does not."""
    last = result
    for _ in range(2):
        with roomy():
            last = run_diff(case, result.seed, shells, timeout)
        if last.status != "DIFF":
            return last.status, last
    return "DIFF", last


# ---------------------------------------------------------------- signatures and labels

def norm_line(line, kind):
    line = line[:400]
    line = re.sub(r"\b[xX]'[0-9a-fA-F]*'", "X", line)
    line = re.sub(r"'[^']*'", "S", line)
    if kind == "err":
        line = re.sub(r"\s*\((\d+)\)\s*$", r" <\1>", line)
        code = re.search(r" <\d+>$", line)
        body = line[:code.start()] if code else line
        body = re.sub(r"((?:failed|no such [a-z ]+|already exists|syntax error)): .*", r"\1: I", body)
        body = re.sub(r'"[^"]*"', "Q", body)
        body = re.sub(r"\d+(\.\d+)?", "N", body)
        return (body[:120] + (code.group(0) if code else "")).strip()
    line = re.sub(r"0x[0-9a-fA-F]+", "N", line)
    line = re.sub(r"-?\d+(\.\d+)?([eE][+-]?\d+)?", "N", line)
    line = re.sub(r"(?<![A-Za-z])(?!(?:N|S|X|NULL|Inf)(?![A-Za-z]))[A-Za-z]+", "a", line)
    line = re.sub(r"a(?:[ _]+a)+", "a", line)
    return line[:60]


def first_hunk(body):
    """First removed and first added line of the first hunk of a unified diff body."""
    minus = plus = None
    hunks = 0
    for line in body:
        if line.startswith("@@"):
            hunks += 1
            if hunks > 1:
                break
        elif line.startswith("-") and minus is None:
            minus = line[1:]
        elif line.startswith("+") and plus is None:
            plus = line[1:]
    return minus, plus


def functions_of(line):
    """The builtin functions a statement calls, to tell apart differences of one shape."""
    names = {n.lower() for n in re.findall(r"\b([A-Za-z_]\w*)\s*\(", line)}
    return sorted(n for n in names if n in FUNCTIONS or n.startswith(("json", "fts", "rtree")))


def first_differing_prefix(case, seed, shells, timeout=TIMEOUT):
    """For a difference only in files: the line after which the files first differ (bisection)."""
    with open(case, "rb") as f:
        lines = f.read().splitlines(True)
    lo, hi = 1, len(lines)
    with tempfile.TemporaryDirectory() as d:
        part = os.path.join(d, "prefix.sql")
        while lo < hi:
            mid = (lo + hi) // 2
            with open(part, "wb") as f:
                f.write(b"".join(lines[:mid]))
            r = run_diff(part, seed, shells, timeout, NO_PERF)
            if r.status == "DIFF" and "files" in parse_log(r.log):
                hi = mid
            else:
                lo = mid + 1
    return lo or None


def statement_kind(line):
    s = line.strip()
    if not s:
        return "?"
    if s.startswith("."):
        return s.split()[0]
    words = re.findall(r"[A-Za-z_][A-Za-z_0-9]*", s)
    if not words:
        return "?"
    first = words[0].upper()
    if first == "PRAGMA":
        m = re.match(r"(?i)pragma\s+(?:\w+\s*\.\s*)?(\w+)", s)
        return "PRAGMA " + m.group(1).lower() if m else "PRAGMA"
    if first in ("CREATE", "DROP", "ALTER"):
        m = re.search(r"(?i)\b(virtual\s+table|table|index|view|trigger)\b", s)
        kind = first + (" " + " ".join(m.group(1).upper().split()) if m else "")
        using = re.search(r"(?i)\busing\s+(\w+)", s)
        return kind + (" " + using.group(1).lower() if using else "")
    if first in ("SELECT", "WITH"):
        extra = [n for n, rx in (("MATCH", r"(?i)\bmatch\b"), ("OVER", r"(?i)\bover\b")) if re.search(rx, s)]
        return " ".join([first] + extra)
    return first


def echo_divergence(case, seed, shells, timeout=TIMEOUT):
    """Line number (1-based) of the statement whose output differs first, or None."""
    lines = text_of(case).split("\n")
    index = {}
    for n, line in enumerate(lines, 1):
        if line.strip():
            index.setdefault(line.strip(), []).append(n)
    outs = []
    with tempfile.TemporaryDirectory() as d:
        script = os.path.join(d, "case.sql")
        with open(script, "wb") as f, open(case, "rb") as src:
            f.write(b".echo on\n" + src.read())
        for key in ("orig", "ox"):
            work = os.path.join(d, key)
            os.mkdir(work)
            if seed:
                shutil.copyfile(seed, os.path.join(work, "test.db"))
            _, out, _ = run_shells(["timeout", str(timeout), shells[key], "-batch", "test.db"],
                                   timeout + 30, script, cwd=work, stdin_path=script)
            outs.append(out[:4_000_000].decode("utf-8", "replace").split("\n"))
    a, b = outs
    at = next((i for i in range(min(len(a), len(b))) if a[i] != b[i]),
              min(len(a), len(b)) if len(a) != len(b) else None)
    if at is None:
        return None
    # The echoed statements before the difference, followed in order through the case.
    seen = 0
    for line in a[:at]:
        later = [n for n in index.get(line.strip(), []) if n > seen]
        if later:
            seen = later[0]
    return seen or None


def everything(shell, case, seed, timeout=TIMEOUT):
    """What one run of a case leaves: exit code, stdout, stderr and the files, whole."""
    with tempfile.TemporaryDirectory() as d:
        if seed:
            shutil.copyfile(seed, os.path.join(d, "test.db"))
        rc, out, err = run_shells(["timeout", str(timeout), shell, "-batch", "test.db"], timeout + 30, case, cwd=d,
                                  stdin_path=case)
        files = []
        for base, _, names in os.walk(d):
            for n in names:
                path = os.path.join(base, n)
                with open(path, "rb") as f:
                    files.append((os.path.relpath(path, d), hashlib.sha256(f.read()).hexdigest()))
    return rc, out, err, tuple(sorted(files))


def original_varies(case, seed, shells, runs=20):
    """True if the original gives several results for the case, and each result of ox-sqlite is one of them.

    diff_run.sh runs the original only twice: a result that changes from run to run can pass
    as a difference. An ox-sqlite result that the original never gave stays a difference."""
    orig = {everything(shells["orig"], case, seed) for _ in range(runs)}
    return len(orig) > 1 and {everything(shells["ox"], case, seed) for _ in range(5)} <= orig


def byte_detail(case, seed, shells, timeout=TIMEOUT):
    """Where stdout and the database files of the two engines first differ, printably.

    For what diff_run.sh's log cannot show: binary output and file contents."""
    got = []
    with tempfile.TemporaryDirectory() as d:
        for key in ("orig", "ox"):
            work = os.path.join(d, key)
            os.mkdir(work)
            if seed:
                shutil.copyfile(seed, os.path.join(work, "test.db"))
            _, out, _ = run_shells(["timeout", str(timeout), shells[key], "-batch", "test.db"],
                                   timeout + 30, case, cwd=work, stdin_path=case)
            files = {}
            for base, _, names in os.walk(work):
                for n in names:
                    path = os.path.join(base, n)
                    with open(path, "rb") as f:
                        files[os.path.relpath(path, work)] = f.read(64_000_000)
            got.append((out, files))
    (out_a, a), (out_b, b) = got
    notes = []
    for name, x, y in [("stdout", out_a, out_b)] + [(n, a.get(n), b.get(n)) for n in sorted(set(a) | set(b))]:
        if x == y:
            continue
        if x is None or y is None:
            notes.append("%s: only written by %s" % (name, "ox-sqlite" if x is None else "the original"))
            continue
        n = min(len(x), len(y))
        lo, hi = 0, n
        while lo < hi:  # length of the common prefix
            mid = (lo + hi + 1) // 2
            lo, hi = (mid, hi) if x[:mid] == y[:mid] else (lo, mid - 1)
        start = max(0, lo - 16)
        show = (lambda v: repr(v[start:lo + 32])) if name == "stdout" else (lambda v: v[start:lo + 16].hex())
        notes.append("%s: sizes %d / %d, first difference at byte %d\n  orig %s\n  ox   %s" % (
            name, len(x), len(y), lo, show(x), show(y)))
    return "\n".join(notes[:4])


def signature(case, result, shells=None, known=(), source=""):
    """(signature, kinds, diverging line or None) of a DIFF result."""
    log = readable(case, result.seed, result.log, shells) if shells else result.log
    sections = parse_log(log)
    functional = [k for k in ("rc", "out", "err", "files") if k in sections]
    kinds = functional or ["perf"]
    case_text = text_of(case)
    lines = case_text.split("\n")
    tag = match_known(known, kinds, full_case_text(case), log)
    tag = " ~#%d" % tag if tag else ""
    panic = next((m.group(1) for l in sections.get("err", [])
                  for m in [re.search(r"^\+.*panicked at (.+?:\d+:\d+)", l)] if m), None)

    at = []
    if "err" in sections:
        for side in first_hunk(sections["err"]):
            m = re.search(r"near line (\d+)", side or "")
            if m:
                at.append(int(m.group(1)))
    if shells and "out" in sections and not panic:
        n = echo_divergence(case, result.seed, shells)
        if n:
            at.append(n)
    if shells and functional == ["files"]:
        n = first_differing_prefix(case, result.seed, shells)
        if n:
            at.append(n)
    line_no = min(at) if at else None
    stmt = statement_kind(lines[line_no - 1]) if line_no and line_no <= len(lines) else "?"

    if panic:
        return "panic at %s%s" % (panic, tag), kinds, line_no
    if kinds == ["perf"]:
        names = [name for name, rx in (
            ("open", r"(?im)^\s*(attach|\.open)\b"), ("fts", r"(?i)\bfts\d"), ("rtree", r"(?i)\brtree"),
            ("recursive", r"(?i)\brecursive\b"), ("trigger", r"(?i)\btrigger\b"), ("vacuum", r"(?i)\bvacuum\b"),
            ("window", r"(?i)\bover\s*\("), ("join", r"(?i)\bjoin\b"), ("wal", r"(?i)\bwal\b"))
                 if re.search(rx, case_text)]
        # In a small case the functions tell slow statements apart; a large one calls too many.
        called = functions_of(case_text) if statement_lines(case_text) <= 10 else []
        what = "+".join(names) or "other"
        if called:
            what += " fn=" + ",".join(called[:5])
        return "perf only, %s cases with %s%s" % (source, what, tag), kinds, None
    if timed_out(result) == "both":
        return "time limit hit by both, what was written by then differs: %s%s" % (",".join(kinds), tag), kinds, None
    parts = ["diff=%s" % ",".join(kinds), "stmt=%s" % stmt]
    if "rc" in sections:
        a, b = first_hunk(sections["rc"])
        parts.append("rc=%s>%s" % (a, b))
    for kind in ("err", "out"):
        if kind in sections:
            a, b = first_hunk(sections[kind])
            if any(l.startswith("Binary files ") for l in sections[kind]):
                parts.append("%s[binary]" % kind)
                continue
            parts.append("%s[-%s +%s]" % (kind, "" if a is None else norm_line(a, kind),
                                          "" if b is None else norm_line(b, kind)))
    if "files" in sections:
        names = sorted({re.sub(r"\d+", "N", l[1:].split("  ", 1)[-1]) for l in sections["files"]
                        if l[:1] in "+-" and "  " in l})
        parts.append("files=%s" % ",".join(names))
    if line_no and line_no <= len(lines) and "err" not in sections:  # an error's text says enough
        called = functions_of(lines[line_no - 1])
        if called:
            parts.append("fn=%s" % ",".join(called[:5]))
    return " ".join(parts) + tag, kinds, line_no


def full_case_text(case):
    """The case, preceded by the SQL and patch that build its seed."""
    stem = case[:-4]
    return "".join(text_of(stem + ext, 200_000) for ext in (".base.sql", ".patch")) + text_of(case, 800_000)


def load_known(path):
    if not os.path.exists(path):
        return []
    with open(path, encoding="utf-8") as f:
        entries = json.load(f)
    for e in entries:
        e["_all"] = [re.compile(p) for p in [e["pattern"]] + e.get("also", [])]
        e.setdefault("at_least", 1)
    return entries


def accounted(only, log, paired=(), max_changed=None):
    """True if the log shows the whole difference and every changed line of it is one of `only`.

    only: {kind: [regexes a '-' or '+' line must match in full]}; a kind not named may not differ.
    paired: kinds with as many lines removed as added. max_changed: changed lines in all."""
    changes = changed_lines(log)
    if not changes:
        return False
    for kind, lines in changes.items():
        if not lines or not all(any(re.fullmatch(p, l) for p in only.get(kind, ())) for l in lines):
            return False
        if kind in paired and 2 * sum(l.startswith("-") for l in lines) != len(lines):
            return False
    return max_changed is None or sum(map(len, changes.values())) <= max_changed


def matching(known, kinds, case_text, log):
    """The first known.json entry that matches, else None.

    Every regex of an entry ('pattern' and 'also') must be found in the case followed by
    its diff, 'pattern' at least 'at_least' times; 'kinds', if given, must cover every kind
    that differs; with 'only' (and 'paired', 'max_changed': see accounted()) the diff must
    hold nothing but the lines of the issue."""
    text = case_text + "\n=====\n" + log
    for e in known:
        if e.get("kinds") and not set(kinds) <= set(e["kinds"]):
            continue
        if e.get("only") and not accounted(e["only"], log, e.get("paired", ()), e.get("max_changed")):
            continue
        if all(r.search(text) for r in e["_all"]) and (
                e["at_least"] < 2 or sum(1 for _ in e["_all"][0].finditer(text)) >= e["at_least"]):
            return e
    return None


def match_known(known, kinds, case_text, log):
    """Issue number of the first known.json entry that matches (see matching()), else None."""
    e = matching(known, kinds, case_text, log)
    return e["issue"] if e else None


def irreducible(entry, sql, log):
    """True if a case that did not get small is all the same no more than this entry's issue.

    For an issue that needs many statements (the entry's 'irreducible'): the whole difference
    is of the issue ('only'), and the statement that fails first, as named by the added error
    line, is one of 'statement' with at least 'before_error' of them before it."""
    spec = entry.get("irreducible")
    if not spec or not accounted(spec["only"], log):
        return False
    failed = next((int(m.group(1)) for l in changed_lines(log).get("err", [])
                   for m in [re.search(r"^\+.*near line (\d+):", l)] if m), 0)
    lines = sql.split("\n")
    if not 0 < failed <= len(lines) or not re.search(spec["statement"], lines[failed - 1]):
        return False
    return sum(1 for l in lines[:failed - 1] if re.search(spec["statement"], l)) >= spec["before_error"]


def statement_lines(text):
    return sum(1 for l in text.split("\n") if l.strip() and not l.lstrip().startswith(("--", ".")))


def norm_message(text):
    """An error text of the shell without the numbers and names of its case."""
    text = re.sub(r"\s*\(\d+\)\s*$", "", text.strip()[:1000])  # (the regexes are slow on a huge one)
    text = re.sub(r"\b[xX]'[^']*'|'[^']*'|\"[^\"]*\"|`[^`]*`|\[[^\]]*\]", "Q", text)
    text = re.sub(r"\b(no such [a-z ]+|unknown [a-z ]+|duplicate [a-z ]+|ambiguous column name|constraint failed"
                  r"|syntax error|with this name|reserved for internal use): .*", r"\1: X", text)
    text = re.sub(r"\b\w+\(\)", "X()", text)
    text = re.sub(r"\b(table|index|view|trigger) \S+ (?=already exists|has |may not )", r"\1 X ", text)
    text = re.sub(r"\b(named|cannot modify) (?!X\b)[^\s:]+", r"\1 X", text)
    text = re.sub(r"\b\d+(?:st|nd|rd|th)\b", "Nth", text)
    text = re.sub(r"\b(?=\w*[A-Za-z])(?=\w*[\d_])\w+(?:\.\w+)*|\b[A-Za-z_]\w*\.\w+(?:\.\w+)*", "X", text)
    text = re.sub(r"-?\b\d+(\.\d+)?([eE][+-]?\d+)?\b", "N", text)
    return text[:120]


def count_errors(case, seed, orig, timeout=TIMEOUT):
    """(statements, statements that failed, Counter of their messages) of one case on the original."""
    err = run_engine(orig, case, seed, timeout)[1]
    found = re.findall(rb"(?m)^(?:(?:Parse |Runtime )?[Ee]rror(?: near line \d+)?:|Error near line \d+:)(.*)$", err)
    messages = collections.Counter(norm_message(m.decode("utf-8", "replace")) for m in found)
    return statement_lines(text_of(case)), len(found), messages


def file_hash(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def self_check(shells, tmp):
    """The comparison must see a planted difference and must not see one where there is none."""
    if file_hash(shells["orig"]) == file_hash(shells["ox"]):
        print("self-check: ORIG_SQLITE3 and OX_SQLITE3 are the same program: nothing would be compared")
        return False
    case = os.path.join(tmp, "selfcheck.sql")
    with open(case, "w") as f:
        f.write("CREATE TABLE t(a);\nINSERT INTO t VALUES(1);\nSELECT a FROM t;\n")
    wrapper = os.path.join(tmp, "altered-sqlite3")
    with open(wrapper, "w") as f:
        f.write('#!/bin/sh\n%s "$@"\nrc=$?\necho qa-planted-difference\nexit $rc\n' % shlex.quote(shells["orig"]))
    os.chmod(wrapper, 0o755)
    seeded = os.path.join(tmp, "selfcheck-seeded.sql")
    shutil.copyfile(case, seeded)
    with open(seeded[:-4] + ".base.sql", "w") as f:
        f.write("CREATE TABLE s(x);\nINSERT INTO s VALUES(2);\n")
    for name, path, ox, want in (("planted difference", case, wrapper, "DIFF"),
                                 ("identical shells", case, shells["orig"], "SAME"),
                                 ("identical shells with a seed", seeded, shells["orig"], "SAME")):
        r = run_case(path, dict(shells, ox=ox), perf_ratio=NO_PERF)
        if r.status != want:
            print("self-check '%s': expected %s, got %s\n%s" % (name, want, r.status, clip(r.log, 30)))
            return False
    return True


# ---------------------------------------------------------------- fuzzing

def new_stats():
    return {"cases": 0, "statements": 0, "sampled": 0, "sampled_statements": 0, "sampled_errors": 0,
            "SAME": 0, "DIFF": 0, "FLAKY": 0, "ERROR": 0, "timeouts": 0, "perf_unconfirmed": 0,
            "perf_unchecked": 0, "not_run": 0, "secs": 0.0, "rounds": 0, "note": "",
            "messages": collections.Counter()}


class Fuzzer:
    def __init__(self, shells, known, results, tmp, jobs):
        self.shells, self.known, self.results, self.tmp, self.jobs = shells, known, results, tmp, jobs
        self.stats = collections.OrderedDict()
        self.clusters = collections.OrderedDict()  # signature -> dict
        self.samples = collections.defaultdict(list)  # (source, status) -> [text]
        self.failures = []
        self.kept = 0
        self.gen_secs = {}
        self.said = set()
        self.lock = threading.Lock()
        self.pending = 0

    def keep(self, case):
        """Move a case and its companions out of the round's folder."""
        self.kept += 1
        d = os.path.join(self.tmp, "kept", str(self.kept))
        os.makedirs(d)
        stem = case[:-4]
        for ext in (".sql", ".base.sql", ".patch", ".db"):
            if os.path.exists(stem + ext):
                shutil.move(stem + ext, os.path.join(d, os.path.basename(stem) + ext))
        return os.path.join(d, os.path.basename(case))

    def sample(self, source, status, case, log):
        bucket = self.samples[(source, status)]
        if len(bucket) >= SAMPLES:
            return
        name = os.path.basename(case)
        d = os.path.join(self.results, "samples", "%s-%s" % (status, name[:-4]))
        os.makedirs(d, exist_ok=True)
        for ext in (".sql", ".base.sql", ".patch"):
            if os.path.exists(case[:-4] + ext):
                shutil.copy(case[:-4] + ext, d)
        with open(os.path.join(d, "log"), "w") as f:
            f.write(clip(log, 200, 2000) + "\n")
        bucket.append("--- %s %s\n%s\n%s" % (status, name, clip(text_of(case, 20000), 12, 200), clip(log, 14, 200)))

    def one(self, case, deadline, count_stmts):
        """Worker: judge one case. A harness exception is an ERROR case, not the end of the run."""
        if time.time() > deadline:
            return None
        try:
            return self.judge(case, count_stmts)
        except Exception:
            log = "driver: " + traceback.format_exc()
            return {"case": case, "result": Result("ERROR", log, None, 0, 0, 0.0), "statements": 0, "errors": None}

    def judge(self, case, count_stmts):
        """SAME cases are deleted at once."""
        result = run_case(case, self.shells)
        out = {"case": case, "result": result, "statements": statement_lines(text_of(case)), "errors": None}
        if count_stmts and result.status in ("SAME", "DIFF"):
            out["errors"] = count_errors(case, result.seed, self.shells["orig"])
        if result.status == "SAME":
            for ext in (".sql", ".base.sql", ".patch", ".db"):
                try:
                    os.remove(case[:-4] + ext)
                except FileNotFoundError:
                    pass
        elif result.status == "DIFF" and not load_sensitive(result):
            out["sig"] = signature(case, result, self.shells, self.known)
        return out

    def unjudged(self, source, case, log):
        """A case the harness itself could not judge (a seed that cannot be built is counted only)."""
        if log.startswith(("building the seed", "bad patch", "CASE.patch")) or (source, "error") in self.said:
            return
        self.said.add((source, "error"))
        self.failures.append("source %s: the harness could not judge %s\n%s" % (
            source, os.path.basename(case), clip(log, 12, 200)))

    def add_diff(self, source, seed, count, item):
        sig, kinds, line_no = item["sig"]
        c = self.clusters.get(sig)
        if c is None:
            c = self.clusters[sig] = {"signature": sig, "count": 0, "sources": collections.Counter(), "members": []}
        c["count"] += 1
        c["sources"][source] += 1
        result = item["result"]._replace(log=clip(item["result"].log, 200, 2000))
        if len(self.clusters) > 200 and c["members"]:  # keep memory and disk small
            return
        member = {"statements": item["statements"], "kinds": kinds, "line": line_no, "result": result,
                  "origin": "sources/%s.py --seed %d --count %d" % (source, seed, count),
                  "name": os.path.basename(item["case"]), "case": item["case"]}
        worst = max(range(len(c["members"])), key=lambda i: c["members"][i]["statements"], default=None)
        if len(c["members"]) < KEEP_MEMBERS or member["statements"] < c["members"][worst]["statements"]:
            member["case"] = self.keep(item["case"])
            if member["result"].seed:
                member["result"] = member["result"]._replace(seed=member["case"][:-4] + ".db")
            if len(c["members"]) < KEEP_MEMBERS:
                c["members"].append(member)
            else:
                c["members"][worst] = member

    def round(self, source, path, seed, count, deadline, env, gen_timeout=900, round_s=600, fail_on=None):
        st = self.stats[source]
        start = time.time()
        rdir = os.path.join(self.tmp, "round")
        shutil.rmtree(rdir, ignore_errors=True)
        said = []
        cases, error = generate(path, seed, count, rdir, env=env, timeout=gen_timeout, messages=said)
        self.gen_secs[source] = time.time() - start
        text = said[0] if said else ""
        if text and source not in self.said:
            self.said.add(source)
            print("source %s says (first round):\n%s" % (source, clip(text, 8)))
        bad = re.search(fail_on, text) if fail_on else None
        if bad and (source, "blind") not in self.said:
            self.said.add((source, "blind"))
            self.failures.append("source %s is partly blind: it says %r\n%s" % (source, bad.group(0), clip(text, 8)))
        if error:
            st["note"] = "FAILED to generate (seed %d)" % seed
            self.failures.append("source %s, seed %d: %s" % (source, seed, error))
            st["secs"] += time.time() - start
            return False
        st["rounds"] += 1
        if len(cases) < count:
            st["note"] = "wrote %d of %d cases (seed %d)" % (len(cases), count, seed)
            if len(cases) < count / 2:
                self.failures.append("source %s, seed %d: %s" % (source, seed, st["note"]))
        # A slow generator must not use up the time in which its own cases are run.
        until = min(deadline, max(start + round_s, time.time() + 120))
        step = max(1, len(cases) // STMT_SAMPLE)
        slow = []
        with concurrent.futures.ThreadPoolExecutor(self.jobs) as pool:
            want = lambda i: i % step == 0 and st["sampled"] + i // step < STMT_SAMPLE_MAX
            futures = [pool.submit(self.one, c, until, want(i)) for i, c in enumerate(cases)]
            for future in concurrent.futures.as_completed(futures):
                item = future.result()
                if item is None:
                    st["not_run"] += 1
                    continue
                r = item["result"]
                st["cases"] += 1
                st["statements"] += item["statements"]
                if item["errors"]:
                    st["sampled"] += 1
                    st["sampled_statements"] += item["errors"][0]
                    st["sampled_errors"] += item["errors"][1]
                    st["messages"] += item["errors"][2]
                if max(r.orig_ms, r.ox_ms) >= TIMEOUT * 1000 or (r.status == "DIFF" and timed_out(r)):
                    st["timeouts"] += 1
                if r.status == "DIFF" and "sig" not in item:
                    slow.append(item)
                    continue
                st[r.status] += 1
                if r.status == "DIFF":
                    self.add_diff(source, seed, count, item)
                elif r.status != "SAME":
                    self.sample(source, r.status, item["case"], r.log)
                    if r.status == "ERROR":
                        self.unjudged(source, item["case"], r.log)
        # The pool is empty now: the reruns have the machine to themselves.
        slow_until = time.time() + PERF_ROUND_S
        # (time limits first: a hang must not be the one for which no time is left)
        for item in sorted(slow, key=lambda i: (timed_out(i["result"]) is None, i["case"])):
            first = signature(item["case"], item["result"], None, self.known, source)
            limit = timed_out(item["result"])
            have = self.clusters.get(first[0])
            if first[1] == ["perf"] and have and have["count"] >= PERF_ENOUGH:
                st["perf_unchecked"] += 1
                continue
            if time.time() > slow_until:
                st["perf_unchecked"] += 1
                self.sample(source, "SLOW-UNCHECKED", item["case"], item["result"].log)
                continue
            status, again = confirm(item["case"], item["result"], self.shells)
            if status == "SAME":
                st["SAME"] += 1
                st["perf_unconfirmed"] += 1
                if limit:  # an intermittent hang looks like this: show one
                    self.sample(source, "TIMEOUT-NOT-CONFIRMED", item["case"], item["result"].log)
                continue
            st[status] += 1
            if status == "DIFF":
                item["result"] = again
                item["sig"] = signature(item["case"], again, self.shells, self.known, source)
                self.add_diff(source, seed, count, item)
            else:
                self.sample(source, status, item["case"], again.log)
        shutil.rmtree(rdir, ignore_errors=True)
        st["secs"] += time.time() - start
        return True

    def fuzz(self, plan, sources_dir, deadline, env):
        active = []
        for s in plan["sources"]:
            name = s["name"]
            self.stats[name] = new_stats()
            path = os.path.join(sources_dir, name + ".py")
            if not os.path.isfile(path):
                self.stats[name]["note"] = "skipped: sources/%s.py is missing" % name
                print("note: " + self.stats[name]["note"])
            elif s.get("share", 0) > 0:
                active.append((s, path))
        next_seed = {s["name"]: plan["seed"] for s, _ in active}
        start, last_print = time.time(), 0.0
        failed_in_row = collections.Counter()
        while active and deadline - time.time() > 1:
            s, path = min(active, key=lambda a: self.stats[a[0]["name"]]["secs"] / a[0]["share"])
            name = s["name"]
            seed = next_seed[name]
            next_seed[name] += 1
            if self.gen_secs.get(name, 0) > deadline - time.time():
                active = [a for a in active if a[0]["name"] != name]  # no time for another round
                continue
            if self.round(name, path, seed, s["cases"], deadline, env, plan.get("gen_timeout_s", 900),
                          plan.get("round_s", 600), s.get("fail_on")):
                failed_in_row[name] = 0
            else:
                failed_in_row[name] += 1
                print("source %s failed to generate (details at the end)" % name)
                if failed_in_row[name] >= 2:
                    print("source %s dropped" % name)
                    active = [a for a in active if a[0]["name"] != name]
            if time.time() - last_print > 180 or deadline - time.time() <= 1 or not active:
                last_print = time.time()
                tot = self.total()
                print("%5ds cases %d diff %d flaky %d error %d clusters %d, %d MB free, memory %d MB (least %d)" % (
                    time.time() - start, tot["cases"], tot["DIFF"], tot["FLAKY"], tot["ERROR"], len(self.clusters),
                    shutil.disk_usage(self.tmp).free >> 20, guard.available(), guard.least))
                self.write_summary([])

    def total(self):
        tot = new_stats()
        for st in self.stats.values():
            for k, v in st.items():
                if k != "note":
                    tot[k] += v
        return tot

    def judge_sources(self):
        """A source that ran little, or whose cases cannot be judged, is a harness failure."""
        for name, st in self.stats.items():
            if st["note"].startswith("skipped"):
                self.failures.append("source %s %s" % (name, st["note"]))
                continue
            n = st["cases"]
            if not n:
                self.failures.append("source %s ran no case" % name)
                continue
            if st["ERROR"] > max(5, n // 20) or st["ERROR"] == n:
                self.failures.append("source %s: %d of %d cases could not be judged" % (name, st["ERROR"], n))
            if st["FLAKY"] > max(5, n * FLAKY_MAX // 100):
                self.failures.append("source %s: %d of %d cases are flaky on the original" % (name, st["FLAKY"], n))
            if st["sampled_statements"] >= 100:
                pct = 100.0 * st["sampled_errors"] / st["sampled_statements"]
                if pct > ERRORED_MAX:
                    self.failures.append("source %s: %.0f%% of the sampled statements fail on the original" % (name, pct))
                elif pct > ERRORED_WARN and not st["note"]:
                    st["note"] = "WARNING: %.0f%% of statements fail" % pct

    # ------------------------------------------------------------ reducing

    def reduce_safely(self, c, deadline, per_cluster, jobs):
        """Each cluster gets its share of the time that is left, at most per_cluster seconds."""
        with self.lock:
            share = (deadline - time.time()) * jobs / max(1, self.pending)
            self.pending -= 1
        try:
            self.reduce_cluster(c["id"], c, deadline, min(per_cluster, max(45, share)))
        except Exception:
            self.failures.append("reducing c%03d: %s" % (c["id"], traceback.format_exc()))
            m = c["members"][0]
            c.update(rep=m, reduced=None, reduced_log=m["result"].log, reduced_sig=None, converged=False,
                     slipped=False, why="the reduction failed")

    def reduce_cluster(self, cid, c, deadline, per_cluster):
        member = min(c["members"], key=lambda m: m["statements"])
        d = os.path.join(self.results, "clusters", "c%03d" % cid)
        os.makedirs(d, exist_ok=True)
        case, seed, result = member["case"], member["result"].seed, member["result"]
        stem = case[:-4]
        shutil.copyfile(case, os.path.join(d, "case.sql"))
        for ext, name in ((".base.sql", "base.sql"), (".patch", "patch"), (".db", "case.db")):
            if os.path.exists(stem + ext):
                shutil.copyfile(stem + ext, os.path.join(d, name))
        c.update(rep=member, dir=d, reduced=None, reduced_log=result.log, reduced_kinds=member["kinds"],
                 reduced_sig=None, why="", converged=False, slipped=False)
        budget = min(per_cluster, deadline - time.time())
        if budget < 5:
            c.update(reduced=os.path.join(d, "case.sql"), why="not reduced: out of reduction time")
            return
        perf = member["kinds"] == ["perf"]
        ratio = None if perf else NO_PERF
        work = os.path.join(d, "work.sql")
        shutil.copyfile(case, work)
        reduced = os.path.join(d, "reduced.sql")
        if perf:  # name the slow statement before any line-by-line work
            start = time.time()
            self.slow_first(c, work, seed, min(PERF_FIND_S, budget / 2))
            budget -= time.time() - start
        lines = text_of(case, 50_000_000).split("\n")
        # First try to drop everything after the statement that differs first.
        if member["line"] and member["line"] < len(lines) - 1:
            cut = os.path.join(d, "cut.sql")
            with open(case, "rb") as src, open(cut, "wb") as out:
                out.write(b"".join(src.read().splitlines(True)[:member["line"]]))
            r = run_diff(cut, seed, self.shells, perf_ratio=ratio)
            if r.status == "DIFF" and set(k for k in ("rc", "out", "err", "files") if k in parse_log(r.log)) \
                    == set(member["kinds"]):
                os.replace(cut, work)
            else:
                os.remove(cut)
        max_runs = max(10, min(MAX_RUNS, int(0.8 * budget / max(0.02, result.secs))))
        env = dict(os.environ, ORIG_SQLITE3=self.shells["orig"], OX_SQLITE3=self.shells["ox"],
                   TIMEOUT=str(TIMEOUT), MAX_RUNS=str(max_runs))
        if ratio:
            env["PERF_RATIO"] = ratio
        cmd = ["bash", REDUCE, work, reduced] + ([seed] if seed else [])
        rc, out, err = run_shells(cmd, budget, work, env=env) if budget >= 5 else (None, b"", b"")
        if budget < 5:
            c["why"] = "not reduced: out of reduction time"
            os.replace(work, reduced)
        elif rc != 0 or not os.path.exists(reduced):
            c["why"] = "not reduced: " + ("reduce.sh ran out of time" if rc is None else
                                          clip((out + err).decode("utf-8", "replace"), 3))
            os.replace(work, reduced)
        else:
            os.remove(work)
            ran = re.search(rb"lines in (\d+) runs", out)
            c["converged"] = bool(ran) and int(ran.group(1)) < max_runs
        # reduce.sh writes no companions; judge the reduced file beside its own seed.
        r = run_diff(reduced, seed, self.shells, perf_ratio=ratio)
        if r.status != "DIFF":
            c["why"] = c["why"] or "the reduced case gave %s when run again" % r.status
            shutil.copyfile(os.path.join(d, "case.sql"), reduced)
        else:
            sig, kinds, _ = signature(reduced, r, self.shells, (), ",".join(sorted(c["sources"])))
            c.update(reduced_log=r.log, reduced_kinds=kinds, reduced_sig=sig)
            # reduce.sh keeps any difference: it may have moved to another one than the case was found with
            before = re.sub(r" (fn=|~#)\S+", "", c["signature"])
            c["slipped"] = not before.startswith("perf only") and before != re.sub(r" fn=\S+", "", sig)
        c["reduced"] = reduced
        if "files" in c["reduced_kinds"] or "\nBinary files " in c["reduced_log"]:
            c["detail"] = byte_detail(reduced, seed, self.shells)
        with open(os.path.join(d, "diff.log"), "w") as f:
            f.write(clip(c["reduced_log"], 200, 2000) + "\n" + c.get("detail", "") + "\n" + c.get("slow", ""))

    def slow_first(self, c, work, seed, budget):
        """Find the slow statement of a slow-only case (c["slow"]) and cut `work` down to it.

        The statement alone if that is as slow by itself, else the case up to it."""
        deadline = time.time() + budget
        found = slow_statement(work, seed, self.shells, budget)
        if not found:
            c["slow"] = "timed once more, ox-sqlite was not slower"
            return
        c["slow"] = describe_slow(found)
        if not found["done"]:
            return
        cut = work[:-4] + "-cut.sql"
        tries = [(found["sql"][-1:], found["own"][1] / 2)] if found["single"] else []
        for sql, at_least_ms in tries + [(found["sql"], 0)]:
            if time.time() > deadline:
                return
            with open(cut, "wb") as f:
                f.write(b"".join(sql))
            r = run_diff(cut, seed, self.shells)
            if r.status == "DIFF" and set(parse_log(r.log)) == {"perf"} and r.ox_ms >= at_least_ms:
                os.replace(cut, work)
                return
            os.remove(cut)

    def caused_by(self, case, seed, lines):
        """True if the case without the lines that match `lines` shows no difference."""
        with open(case, "rb") as f:
            kept = [l for l in f.read().split(b"\n") if not re.search(lines.encode(), l)]
        with tempfile.TemporaryDirectory() as d:
            part = os.path.join(d, "without.sql")
            with open(part, "wb") as f:
                f.write(b"\n".join(kept))
            return run_diff(part, seed, self.shells, perf_ratio=NO_PERF).status == "SAME"

    def label(self, c):
        """The label by known.json; a case that would be new is first checked for an unstable original."""
        found = self.label_known(c)
        rep = c["rep"]
        if found in ("NEW", "unreduced") and rep["kinds"] != ["perf"] and rep["result"].secs < 5 \
                and original_varies(rep["case"], rep["result"].seed, self.shells):
            return "original varies"
        return found

    def label_known(self, c):
        """'known #N' only if the found case and its reduced form both match issue N."""
        rep = c["rep"]
        seed = rep["result"].seed
        seed_sql = "".join(text_of(rep["case"][:-4] + e, 200_000) for e in (".base.sql", ".patch"))
        found = matching(self.known, rep["kinds"], full_case_text(rep["case"]),
                         readable(rep["case"], seed, rep["result"].log, self.shells))
        before = found["issue"] if found else None
        if not c["reduced"]:
            return ("looks like #%d, not reduced" % before) if before else "unreduced"
        log = readable(c["reduced"], seed, c["reduced_log"], self.shells)
        left = matching(self.known, c["reduced_kinds"], seed_sql + text_of(c["reduced"]), log)
        after = left["issue"] if left else None
        small = statement_lines(text_of(c["reduced"])) <= 15
        if before and after == before and c["reduced_sig"]:
            # an entry with 'without': the lines of the issue must be all that makes a difference
            for which, entry, case in (("found", found, rep["case"]), ("reduced", left, c["reduced"])):
                if entry.get("without") and not self.caused_by(case, seed, entry["without"]):
                    c["why"] = (c["why"] + " " if c["why"] else "") + \
                        "the %s case differs also without the lines of #%d: not labelled" % (which, after)
                    return "NEW"
            # half reduced, the lines of another cause may still be there
            if c["converged"] or small or irreducible(left, text_of(c["reduced"]), log):
                return "known #%d" % after
            return "looks like #%d, half reduced" % after
        if before and after == before:  # the difference did not show again: nothing smaller to judge by
            return "looks like #%d, not reduced" % before
        if before and after and c["reduced_sig"]:  # e.g. a case with two issues, of which the reducer kept one
            return "looks like #%d, reduced to #%d" % (before, after)
        if (before or after) and c["reduced_sig"]:
            c["why"] = (c["why"] + " " if c["why"] else "") + "matched #%s only %s reduction: not labelled" % (
                before or after, "before" if before else "after")
        return "NEW"

    def san_check(self, c):
        """Does the sanitizer build of the original report undefined behaviour on the case?"""
        san = self.shells.get("san")
        if not san or not os.access(san, os.X_OK):
            return "sanitizer: not available"
        with tempfile.TemporaryDirectory() as d:
            seed = c["rep"]["result"].seed
            if seed:
                shutil.copyfile(seed, os.path.join(d, "test.db"))
            # (it reserves terabytes of address space, so ulimit -v is no limit for it)
            env = dict(os.environ, ASAN_OPTIONS="detect_leaks=0:hard_rss_limit_mb=%d" % (MEMORY_CAP_KB >> 10))
            rc, _, err = run_shells(["timeout", "60", san, "-batch", "test.db"], 90, c["reduced"], env=env,
                                    cwd=d, stdin_path=c["reduced"])
        hit = re.search(rb"(?m)^.*(runtime error: |ERROR: AddressSanitizer).*$", err)
        if hit:
            return "sanitizer: FIRED: " + hit.group(0).decode("utf-8", "replace")[:200]
        if rc is None or b"hard rss limit exhausted" in err:
            return "sanitizer: not judged, it needs too much memory or time"
        return "sanitizer: quiet" if rc in (0, 1) else "sanitizer: run ended with rc %s" % rc

    def reduction_order(self):
        """Every shape of difference gets one cluster reduced before any shape gets a second.

        A shape is the signature without the functions called; the shapes not yet matching a
        known issue come first, then the most frequent."""
        groups = collections.defaultdict(list)
        for c in self.clusters.values():
            groups[shape_of(c)].append(c)
        for g in groups.values():
            g.sort(key=lambda c: (-c["count"], c["signature"]))
        ordered = sorted(groups.items(), key=lambda kv: (" ~#" in kv[0], -sum(c["count"] for c in kv[1]), kv[0]))
        out = []
        for i in range(max(map(len, groups.values()), default=0)):
            out += [g[i] for _, g in ordered if i < len(g)]
        return out

    def reduce_all(self, deadline, per_cluster):
        """Reduce, label and merge. Returns the list of clusters for the report."""
        order = self.reduction_order()
        todo, beyond = order[:MAX_CLUSTERS], order[MAX_CLUSTERS:]
        for cid, c in enumerate(order, 1):
            c["id"] = cid
        alone = lambda m: m["kinds"] == ["perf"] or timed_out(m["result"]) or hit_file_cap(m["result"])
        calm = [c for c in todo if not any(alone(m) for m in c["members"])]
        serial = [c for c in todo if c not in calm]
        if todo:
            print("reducing %d clusters (%d beyond the cap of %d)" % (len(todo), len(beyond), MAX_CLUSTERS))
        calm_weight = len(calm) / self.jobs
        calm_deadline = time.time() + (deadline - time.time()) * calm_weight / max(0.01, calm_weight + len(serial))
        self.pending = len(calm)
        with concurrent.futures.ThreadPoolExecutor(self.jobs) as pool:
            list(pool.map(lambda c: self.reduce_safely(c, calm_deadline, per_cluster, self.jobs), calm))
        self.pending = len(serial)
        for c in serial:
            with roomy():
                self.reduce_safely(c, deadline, per_cluster, 1)
        for c in todo:
            c["label"] = self.label(c)
        for c in beyond:
            rep = c["members"][0]
            c.update(rep=rep, reduced=None, reduced_log=rep["result"].log, why="beyond the cap of %d" % MAX_CLUSTERS)
            c["label"] = self.label(c)
        # Clusters that shrank to the same statements and the same difference are one.
        merged = collections.OrderedDict()
        for c in todo:
            key = c["signature"]
            if c["reduced_sig"]:
                shape = re.sub(r"\d+", "N", re.sub(r"'[^']*'", "S", text_of(c["reduced"])))
                key = (c["label"], c["reduced_sig"], shape)
            if key in merged:
                first = merged[key]
                first["count"] += c["count"]
                first["sources"].update(c["sources"])
                first.setdefault("merged", []).append(c["id"])
            else:
                merged[key] = c
        return list(merged.values()) + beyond

    # ------------------------------------------------------------ report

    def write_summary(self, clusters):
        def row(name, st):
            rate = st["cases"] / st["secs"] if st["secs"] else 0
            errored = "%d/%d (%.0f%%)" % (st["sampled_errors"], st["sampled_statements"],
                                          100.0 * st["sampled_errors"] / st["sampled_statements"]) \
                if st["sampled_statements"] else "-"
            return "| %s | %d | %d | %s | %d | %d | %d | %d | %d | %d | %d | %d | %.1f | %s |" % (
                name, st["cases"], st["statements"], errored, st["SAME"], st["DIFF"], st["FLAKY"],
                st["ERROR"], st["perf_unconfirmed"], st["perf_unchecked"], st["timeouts"], st["not_run"],
                rate, st["note"])

        out = ["## Differential fuzzing", ""]
        if self.failures:
            out += ["**Harness failures: %d** (the result is not clean)" % len(self.failures), "", "```"]
            out += [clip(f, 15) for f in self.failures] + ["```", ""]
        out += ["| source | cases | statements | errored on original (sampled cases) | SAME | DIFF | FLAKY | ERROR "
               "| slow, not confirmed (in SAME) | slow, not rerun | hit timeout | generated, not run | cases/s | note |",
               "|" + "---|" * 14]
        out += [row(n, st) for n, st in self.stats.items()]
        out.append(row("**total**", self.total()))
        if clusters:
            new = sum(1 for c in clusters if not c["label"].startswith("known"))
            out += ["", "Clusters: %d, of which not labelled as known: %d" % (len(clusters), new), "",
                    "| id | label | source | count | reduced lines | signature |", "|---|---|---|---|---|---|"]
            for c in clusters:
                out.append("| c%03d | %s | %s | %d | %s | %s |" % (
                    c["id"], c["label"], sources_of(c), c["count"], size_of(c),
                    c["signature"].replace("|", "\\|")))
            slow = [c for c in clusters if c.get("slow")]
            if slow:
                out += ["", "### Slow statements", "", "```"]
                out += ["c%03d %s" % (c["id"], c["slow"].replace("\n", "\n     ").replace("```", "` ` `")) for c in slow]
                out.append("```")
        if any(st["messages"] for st in self.stats.values()):
            out += ["", "### Most frequent errors of the original (sampled cases)", "",
                    "Numbers and names replaced (N, X, Q).", "", "```"]
            for name, st in self.stats.items():
                if st["messages"]:
                    out.append("%s:" % name)
                    top = sorted(st["messages"].items(), key=lambda kv: (-kv[1], kv[0]))[:8]
                    out += ["%7d  %s" % (n, m.replace("```", "` ` `")) for m, n in top]
            out.append("```")
        with open(os.path.join(self.results, "summary.md"), "w") as f:
            f.write("\n".join(out) + "\n")

    def report(self, clusters):
        self.write_summary(clusters)
        with open(os.path.join(self.results, "clusters.tsv"), "w") as f:
            f.write("id\tlabel\tsource\tcount\tsignature\treduced_lines\n")
            for c in clusters:
                f.write("c%03d\t%s\t%s\t%d\t%s\t%s\n" % (c["id"], c["label"], sources_of(c), c["count"],
                                                         c["signature"].replace("\t", " "), size_of(c)))
        tot = self.total()
        print("\ncases %d  statements %d  SAME %d  DIFF %d  FLAKY %d  ERROR %d  clusters %d" % (
            tot["cases"], tot["statements"], tot["SAME"], tot["DIFF"], tot["FLAKY"], tot["ERROR"], len(clusters)))
        for (source, status), texts in sorted(self.samples.items()):
            if status in ("FLAKY", "ERROR"):
                print("\n%s: %d %s cases; one of them:" % (source, self.stats[source][status], status))
            else:
                print("\n%s: a %s case:" % (source, status))
            print(texts[0])
        for f in self.failures:
            print("\nHARNESS FAILURE: " + clip(f, 25))
        known = [c for c in clusters if c["label"].startswith("known")]
        for i in range(0, len(known), 8):
            print("known: " + ", ".join("c%03d %s x%d" % (c["id"], c["label"], c["count"]) for c in known[i:i + 8]))
        shapes = collections.OrderedDict()
        for c in clusters:
            if c["why"].startswith("beyond"):
                shapes.setdefault(shape_of(c), []).append(c)
        for shape, group in list(shapes.items())[:40]:
            print("beyond the cap: %d clusters, %d cases, first c%03d: %s" % (
                len(group), sum(c["count"] for c in group), group[0]["id"], shape[:200]))
        if len(shapes) > 40:
            print("beyond the cap: %d more shapes, see clusters.tsv" % (len(shapes) - 40))
        # Last, so that they survive the job log's tail: the largest cluster at the very end.
        new = [c for c in clusters if not c["label"].startswith("known") and c["reduced"]]
        if not new:
            print("\nNo unlabelled cluster.")
            return
        # One full block for each shape of difference, then its variants briefly. Should not
        # everything fit, what is left out are variants first and rare shapes next.
        seen, full, brief = set(), [], []
        for c in sorted(new, key=lambda c: (-c["count"], c["id"])):
            (brief if shape_of(c) in seen else full).append(c)
            seen.add(shape_of(c))
        per = max(18, (REPORT_LINES - 5 * len(brief)) // len(full))
        blocks, used = [], 0
        for c in full + brief:
            text = self.block(c, per) if c in full else self.brief(c)
            if used + text.count("\n") + 1 > REPORT_LINES:
                break
            used += text.count("\n") + 1
            blocks.append((c, text))
        left = len(new) - len(blocks)
        print("\n%d unlabelled clusters follow, the most frequent last.%s" % (
            len(blocks), " %d rarer ones do not fit: see clusters.tsv and the artifact." % left if left else ""))
        for c, text in sorted(blocks, key=lambda b: (b[0] in full, b[0]["count"], -b[0]["id"])):
            print(text)

    def head(self, c):
        return "#### c%03d %s x%d [%s] %s" % (c["id"], c["label"], c["count"], sources_of(c), c["signature"][:250])

    def brief(self, c):
        """A variant of a shape that has its own full block."""
        sql = [l for l in text_of(c["reduced"], 100_000).split("\n") if l.strip()]
        line = sql[-1] if sql else ""
        slow = [clip(c["slow"], 2, 300)] if c.get("slow") else []
        return "\n".join(["", self.head(c)] + slow + [clip(line, 1, 300)])

    def block(self, c, per):
        rep = c["rep"]
        block = ["", self.head(c),
                 "from: %s, case %s; %s" % (rep["origin"], rep["name"], self.san_check(c))]
        if c["why"]:
            block.append("note: " + c["why"].replace("\n", " ")[:250])
        if c.get("slow"):
            block += clip(c["slow"], 2, 300).split("\n")
        room = per - len(block) - 2
        for name, title, share in (("base.sql", "seed SQL", 6), ("patch", "seed patch", 4)):
            path = os.path.join(c["dir"], name)
            if os.path.exists(path):
                n = min(share, max(2, room // 6))
                block += ["-- %s:" % title, clip(text_of(path, 20000), n, 200)]
                room -= n + 1
        if c.get("detail"):
            detail = clip(c["detail"], max(3, room // 4), 250)
            block += ["-- bytes:", detail]
            room -= detail.count("\n") + 2
        if c["slipped"]:
            block += ["-- reduction moved to another difference; the case as found gave:",
                      clip(rep["result"].log, 8, 250)]
            room -= 9
        sql = clip(text_of(c["reduced"], 100_000), max(4, room // 2), 400)
        block += ["-- reduced SQL:", sql, "-- diff:",
                  clip(c["reduced_log"], max(5, room - sql.count("\n") - 1), 250)]
        return "\n".join(block)


def shape_of(c):
    """The signature without the functions called."""
    return re.sub(r" fn=\S+", "", c["signature"])


def sources_of(c):
    return ",".join(sorted(c["sources"]))


def size_of(c):
    return str(sum(1 for l in text_of(c["reduced"]).split("\n") if l.strip())) if c.get("reduced") else "-"


def load_plan(path, env=os.environ):
    with open(path, encoding="utf-8") as f:
        plan = json.load(f)
    if env.get("FUZZ_BUDGET_S"):
        plan["budget_s"] = float(env["FUZZ_BUDGET_S"])
    if env.get("FUZZ_REDUCE_BUDGET_S"):
        plan["reduce_budget_s"] = float(env["FUZZ_REDUCE_BUDGET_S"])
    if env.get("FUZZ_SEED"):
        plan["seed"] = int(env["FUZZ_SEED"])
    plan["seed"] += int(env.get("FUZZ_SEED_ADD") or 0)
    if env.get("FUZZ_SOURCES"):
        names = env["FUZZ_SOURCES"].split(",")
        have = {s["name"]: s for s in plan["sources"]}
        plan["sources"] = [have.get(n, {"name": n, "cases": 500, "share": 0.2}) for n in names]
    if env.get("FUZZ_CASES"):
        for s in plan["sources"]:
            s["cases"] = int(env["FUZZ_CASES"])
    return plan


def main(argv=None):
    ap = argparse.ArgumentParser(description="differential fuzzing driver")
    ap.add_argument("--results", default=os.environ.get("RESULTS_DIR"))
    args = ap.parse_args(argv)
    if not args.results:
        ap.error("--results or RESULTS_DIR is required")
    sys.stdout.reconfigure(line_buffering=True, errors="backslashreplace")
    results = os.path.abspath(args.results)
    os.makedirs(results, exist_ok=True)
    soft, hard = resource.getrlimit(resource.RLIMIT_FSIZE)
    resource.setrlimit(resource.RLIMIT_FSIZE, (FILE_CAP if soft == resource.RLIM_INFINITY
                                               else min(soft, FILE_CAP), hard))
    shells = shells_from_env()
    for key in ("orig", "ox"):
        if not (shells[key] and os.access(shells[key], os.X_OK)):
            print("%s shell is not an executable: %r" % (key, shells[key]))
            return 2
    plan = load_plan(os.environ.get("FUZZ_PLAN") or os.path.join(HERE, "plan.json"))
    known = load_known(os.environ.get("FUZZ_KNOWN") or os.path.join(HERE, "known.json"))
    sources_dir = os.path.abspath(os.environ.get("FUZZ_SOURCES_DIR") or os.path.join(HERE, "sources"))
    jobs = int(os.environ.get("FUZZ_JOBS") or os.environ.get("JOBS") or 0) or len(os.sched_getaffinity(0))
    guard.start()
    start = time.time()
    budget = plan["budget_s"]
    reserve = min(plan.get("reduce_budget_s", budget / 4), budget / 2)
    with tempfile.TemporaryDirectory(prefix="fuzz-") as tmp:
        old_tmp = os.environ.get("TMPDIR"), tempfile.tempdir
        # Every work folder, also of a killed run, goes away with tmp.
        os.makedirs(os.path.join(tmp, "t"))
        os.environ["TMPDIR"] = tempfile.tempdir = os.path.join(tmp, "t")
        try:
            if not self_check(shells, tmp):
                return 2
            shells["orig"] = capped_original(shells["orig"], tmp)
            print("self-check passed: planted difference seen, identical shells SAME; %d jobs, %ds" % (jobs, budget))
            fz = Fuzzer(shells, known, results, tmp, jobs)
            env = dict(os.environ, ORIG_SQLITE3=shells["orig"])
            env.setdefault("QA_ROOT", ROOT)
            # downloads of a source (sqlancer's jars) are kept from round to round
            env.setdefault("SQLANCER_CACHE", os.path.join(tmp, "cache"))
            os.makedirs(env["SQLANCER_CACHE"], exist_ok=True)
            try:
                fz.fuzz(plan, sources_dir, start + budget - reserve, env)
            except Exception:  # what was found so far is still reported
                fz.failures.append("the fuzzing stopped: " + traceback.format_exc())
            fz.judge_sources()
            # Reduction gets what is left of the budget, and in any case part of its reserve.
            deadline = max(start + budget, time.time() + reserve / 2)
            try:
                clusters = fz.reduce_all(deadline, plan.get("reduce_one_s", 300))
            except Exception:  # list them all the same, unreduced
                fz.failures.append("the reduction stopped: " + traceback.format_exc())
                clusters = list(fz.clusters.values())
                for cid, c in enumerate(clusters, 1):
                    c.update(id=cid, label="unreduced", reduced=None, why="")
            fz.report(clusters)
        finally:
            if old_tmp[0] is None:
                os.environ.pop("TMPDIR", None)
            else:
                os.environ["TMPDIR"] = old_tmp[0]
            tempfile.tempdir = old_tmp[1]
    tot = fz.total()
    print("largest process: %d MB" % (resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss // 1024))
    print("least memory left: %d MB; processes killed for it: %d" % (guard.least, guard.kills))
    if fz.failures:  # once more at the very end: the job log shows only the tail
        print("\n%d harness failures (details above and at the top of summary.md):" % len(fz.failures))
        for f in fz.failures[:20]:
            print("HARNESS FAILURE: " + f.strip().split("\n")[0][:300])
    if not tot["cases"]:
        print("HARNESS FAILURE: no case was run")
        return 1
    print("done in %ds%s" % (time.time() - start, ", with harness failures" if fz.failures else ""))
    return 1 if fz.failures else 0


if __name__ == "__main__":
    sys.exit(main())
