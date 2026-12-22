#!/usr/bin/env python3
"""Does this fuzzer catch planted bugs that the earlier test sets missed?

Usage: strength.py RESULTS_DIR      (env: ORIG_SQLITE3; optional QA_ROOT, SQLITE_SRC)

The bugs are mutants of checks/oracle-strength/mutants.json, planted by its mutate.py
(unchanged) into a scratch copy of ox-sqlite, all in one build, switched on by
QA_MUTANT=ID. strength.json names the targets and the budgets:

  budget_s      wall clock of the whole measurement, the build included
  per_mutant_s  time of the runs spent on one mutant (summed over the parallel workers)
  ids           the target mutants
  count, seed   optional: cases asked of each source per round (100), first seed (1)

The sources run from a scratch copy of this repository that lacks the scenarios
written for these very mutants (corpus/mutants/, m*.sql): a catch by one of those,
or by a small change of one, would say nothing about the fuzzer.

Cases are generated in rounds. Each is first run without a mutant; that run records
which mutated lines it executes (QA_REACH_ALL). A case that is SAME then is tried on
every uncaught mutant whose line it executes, the sources taking turns, those that
reach the line most often first. A mutant is caught when the case is DIFF with it
active (and its line ran), SAME without it, and both once more. As in check 1 the
slowdown rule is off: timing noise on a shared runner would count as a catch.

Writes RESULTS_DIR/strength.tsv, strength-notes.md and strength-cases/ID/ (the case
that caught each mutant). Exit 0 when the measurement ran, caught or not; non-zero if it
could not run, or a source never gave a case (the score then says less than it seems).
"""
import collections
import concurrent.futures
import hashlib
import json
import os
import pathlib
import re
import resource
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

HERE = pathlib.Path(__file__).resolve().parent
CHECK = "checks/3-diff-fuzz"
TIMEOUT_S = 15  # per shell run; a case is meant to take well under a second
FILE_CAP = 256 << 20
T0 = time.monotonic()
NOTES = []


def log(msg):
    print("[%6.0fs] %s" % (time.monotonic() - T0, msg), flush=True)


def note(msg):
    NOTES.append(msg)
    log(msg)


NO_KILL = ["bash", "-c", "trap '' XFSZ; exec \"$@\"", "bash"]   # as in drive.py


def run(cmd, timeout, env=None, cwd=None, stdin=None):
    """(exit code or 'timeout', output). The whole process group is killed at the end."""
    with tempfile.TemporaryFile() as out:
        p = subprocess.Popen(NO_KILL + cmd, env=env, cwd=cwd, stdin=stdin or subprocess.DEVNULL, stdout=out,
                             stderr=subprocess.STDOUT, start_new_session=True)
        try:
            rc = p.wait(timeout=max(1, timeout))
        except subprocess.TimeoutExpired:
            rc = "timeout"
        try:
            os.killpg(p.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        p.wait()
        out.seek(max(0, out.seek(0, os.SEEK_END) - (8 << 20)))
        data = out.read()
    return rc, data.decode(errors="replace")


# ---------------------------------------------------------------- the mutated build
def copy_harness(root, dest):
    """This repository without build output and without the scenarios written for the mutants."""
    def ignore(folder, names):
        rel = pathlib.Path(folder).relative_to(root).as_posix()
        out = {n for n in names if n in (".git", "__pycache__") or re.match(r"m\d{4}(\.after)?\.(sql|db)$", n)}
        if rel == ".":
            out |= {"build", "results", "candidates"} & set(names)
        if rel == "corpus":
            out |= {"mutants"} & set(names)
        return out

    shutil.copytree(root, dest, symlinks=True, ignore=ignore)
    (dest / "candidates").mkdir(exist_ok=True)


def function_span(path, line):
    lines = path.read_text().split("\n")
    i = line - 1
    while i >= 0 and not re.match(r"\s*(pub(\([^)]*\))?\s+)?(const\s+)?fn\s", lines[i]):
        i -= 1
    if i < 0:
        return (line, line)
    indent = lines[i][: len(lines[i]) - len(lines[i].lstrip())]
    j = i + 1
    while j < len(lines) and lines[j].rstrip() != indent + "}":
        j += 1
    return (i + 1, j + 1)


def build(root, H, base, targets, deadline):
    """Plant the targets in a copy of ox-sqlite and build H/build/ox. -> {id: why not planted}"""
    rc, out = run(["bash", str(root / "ci/fetch_ox_src.sh")], 900)
    if rc != 0:
        sys.exit("fetch_ox_src.sh failed:\n" + out[-4000:])
    pristine = pathlib.Path(out.strip().splitlines()[-1])
    (H / "build").mkdir()
    if (root / "build/orig").is_dir():
        shutil.copytree(root / "build/orig", H / "build/orig", symlinks=True)
    for p in (root / "build").glob("*"):  # whatever else a source may look for (downloads, tools)
        if p.name not in ("orig", "ox", "ox-src") and not p.name.startswith("qa-shell-"):
            (H / "build" / p.name).symlink_to(p)
    oxsrc = H / "build/ox-src"  # ci/versions.env reads the layout from here
    catalog = base / "targets.json"
    catalog.write_text(json.dumps(list(targets.values()), indent=1))
    mutate = root / "checks/oracle-strength/mutate.py"
    dropped, why = set(), {}
    for attempt in range(1, 8):
        shutil.rmtree(oxsrc, ignore_errors=True)
        shutil.copytree(pristine, oxsrc, symlinks=True, ignore=shutil.ignore_patterns("target"))
        rc, out = run([sys.executable, "-I", str(mutate), "apply", str(catalog), str(oxsrc),
                       "--drop", ",".join(map(str, sorted(dropped)))], 300)
        if rc != 0:
            sys.exit("mutate.py failed:\n" + out[-4000:])
        at = {}
        for line in out.splitlines():
            f = line.split("\t")
            if f[0] == "AT":
                at[int(f[1])] = (f[2], int(f[3]))
            elif f[0] == "BAD":
                why[int(f[1])] = "anchor not found: " + f[3]
        if not at:
            sys.exit("none of the targets can be planted: %s" % why)
        log("build attempt %d with %d mutants" % (attempt, len(at)))
        rc, out = run(["bash", str(H / "ci/build_ox.sh"), str(oxsrc), str(H / "build/ox")], deadline - time.monotonic())
        if rc == 0:
            return why
        newly = {}
        for block in re.split(r"\n(?=(?:error|warning)(?:\[E\d+\])?:)", out):
            if not block.startswith("error"):
                continue
            spots = [(p, int(n)) for p, n in re.findall(r"(?:-->|:::)\s+(\S+?):(\d+):\d+", block)]

            def in_file(p, rel):
                return p.endswith(rel.split("/src/", 1)[-1])

            hit = {m for m, (rel, ln) in at.items() if any(in_file(p, rel) and n == ln for p, n in spots)}
            if not hit:  # the error points elsewhere in a function that holds a mutant
                for m, (rel, ln) in at.items():
                    lo, hi = function_span(oxsrc / rel, ln)
                    if any(in_file(p, rel) and lo <= n <= hi for p, n in spots):
                        hit.add(m)
            for m in hit:
                newly.setdefault(m, block.split("\n", 1)[0][:200])
        if not newly:
            sys.exit("the mutated source does not build (%s) and no mutant explains it:\n%s" % (rc, out[-8000:]))
        for m, head in sorted(newly.items()):
            note("does not compile, dropped: %d %s" % (m, head))
            why[m] = "does not compile: " + head
        dropped |= set(newly)
    sys.exit("still not building after 7 attempts")


# ---------------------------------------------------------------- cases
class Case:
    def __init__(self, source, sql):
        self.source, self.sql, self.seed = source, sql, None
        self.name = sql.name

    def companion(self, suffix):
        return self.sql.with_name(self.sql.name[:-4] + suffix)

    def key(self):
        h = hashlib.sha256()
        for p in (self.sql, self.companion(".base.sql"), self.companion(".patch")):
            h.update(p.read_bytes() if p.exists() else b"-")
            h.update(b"\0")
        return h.hexdigest()

    def make_seed(self, orig, work):
        """Build CASE.db as README.md says. False if that cannot be done."""
        base, patch, db = (self.companion(s) for s in (".base.sql", ".patch", ".db"))
        if base.exists():
            d = pathlib.Path(tempfile.mkdtemp(dir=work))
            with open(base, "rb") as f:
                rc, _ = run([orig, "-batch", "test.db"], 60, cwd=d, stdin=f)
            made = rc in (0, 1) and (d / "test.db").is_file()
            if made:
                shutil.copyfile(d / "test.db", db)
            shutil.rmtree(d, ignore_errors=True)
            if not made:
                return False
        if db.exists():
            self.seed = db
        if patch.exists():
            if not self.seed:
                return False
            with open(db, "r+b") as f:
                for line in patch.read_text().split("\n"):
                    part = line.split()
                    if not part or part[0].startswith("#"):
                        continue
                    f.seek(int(part[0], 16 if part[0].lower().startswith("0x") else 10))
                    f.write(bytes.fromhex("".join(part[1:])))
        return True


class Sources:
    def __init__(self, H, out, env):
        self.dir, self.out, self.env = H / CHECK, out, env
        self.failures = {p.stem: 0 for p in sorted((self.dir / "sources").glob("*.py")) if not p.name.startswith("_")}
        self.seen = set()
        self.gave = dict.fromkeys(self.failures, 0)

    def generate(self, seed, count, jobs, deadline):
        """One round: the new cases of every source that still works."""
        def one(name):
            out = self.out / name / str(seed)
            out.mkdir(parents=True)
            rc, text = run([sys.executable, str(self.dir / "sources" / (name + ".py")), "--seed", str(seed),
                            "--count", str(count), "--out", str(out)],
                           min(600, deadline - time.monotonic()), env=self.env, cwd=self.dir)
            cases = [Case(name, p) for p in sorted(out.glob("*.sql")) if not p.name.endswith(".base.sql")]
            return name, rc, text, cases

        live = [n for n, f in self.failures.items() if f < 2]
        made = []
        with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
            for name, rc, text, cases in pool.map(one, live):
                if rc != 0 or not cases:
                    self.failures[name] += 1
                    note("source %s, seed %d: exit %s, %d cases: %s" % (name, seed, rc, len(cases), text[-600:].strip()))
                else:
                    self.failures[name] = 0
                self.gave[name] += len(cases)
                fresh = []
                for c in cases:
                    k = c.key()
                    if k not in self.seen:
                        self.seen.add(k)
                        fresh.append(c)
                made.append(fresh)
        return interleave(made)


def interleave(lists):
    """a1 b1 c1 a2 b2 ...: every list gets its share of whatever time there is."""
    out = []
    for i in range(max(map(len, lists), default=0)):
        out += [l[i] for l in lists if i < len(l)]
    return out


# ---------------------------------------------------------------- the measurement
class Measure:
    def __init__(self, diff_run, env, work, results, ids, per_mutant_s, deadline):
        self.diff_run, self.env, self.work, self.results = diff_run, env, work, results
        self.per_mutant_s, self.deadline = per_mutant_s, deadline
        self.lock = threading.Lock()
        self.spent = dict.fromkeys(ids, 0.0)
        self.tried = dict.fromkeys(ids, 0)
        self.caught = {}  # id -> (source, case name)
        self.reachers = dict.fromkeys(ids, 0)  # usable cases that execute the line
        self.verdicts = collections.Counter()
        self.per_source = collections.Counter()
        self.ever_reached = set()

    def diff(self, case, mutant, reach_all=None):
        """(diff_run's exit code, its output, did the active mutant's line run)"""
        d = pathlib.Path(tempfile.mkdtemp(dir=self.work))
        env = dict(self.env, TMPDIR=str(d), QA_MUTANT=str(mutant), TIMEOUT=str(TIMEOUT_S), PERF_RATIO="1000000")
        if mutant:
            env["QA_REACH"] = str(d / "reached")
        if reach_all:
            env["QA_REACH_ALL"] = str(reach_all)
        cmd = [str(self.diff_run), str(case.sql)] + ([str(case.seed)] if case.seed else [])
        rc, out = run(cmd, 3 * TIMEOUT_S + 60, env=env)
        reached = (d / "reached").exists()
        shutil.rmtree(d, ignore_errors=True)
        return rc, out, reached

    def probe(self, case):
        """Run the case without a mutant. -> the mutated lines it executes, if it is SAME."""
        if time.monotonic() > self.deadline:
            return set()
        try:
            if not case.make_seed(self.env["ORIG_SQLITE3"], self.work):
                self.verdicts["seed database not built"] += 1
                return set()
        except (OSError, ValueError) as e:
            note("bad seed of %s: %s" % (case.name, e))
            self.verdicts["seed database not built"] += 1
            return set()
        d = pathlib.Path(tempfile.mkdtemp(dir=self.work))
        rc, _, _ = self.diff(case, 0, reach_all=d / "line")
        lines = {int(p.name.rsplit(".", 1)[1]) for p in d.glob("line.*")}
        shutil.rmtree(d, ignore_errors=True)
        verdict = {0: "SAME", 1: "DIFF", 2: "ERROR", 3: "FLAKY"}.get(rc, "ERROR")
        with self.lock:
            self.verdicts[verdict] += 1
            self.per_source[case.source, verdict] += 1
            self.ever_reached |= lines
        return lines if rc == 0 else set()

    def attempt(self, m, case):
        t = time.monotonic()
        rc, out, reached = self.diff(case, m)
        if rc == 1 and reached:
            clean = self.diff(case, 0)[0]
            rc2, out2, reached2 = self.diff(case, m)
            if clean == 0 and rc2 == 1 and reached2:
                self.record(m, case, out2)
            else:
                note("%d: %s not confirmed (without %s, again %s)" % (m, case.name, clean, rc2))
        with self.lock:
            self.spent[m] += time.monotonic() - t
            self.tried[m] += 1

    def record(self, m, case, out):
        with self.lock:
            if m in self.caught:
                return
            self.caught[m] = (case.source, case.name)
            keep = self.results / "strength-cases" / str(m)
            keep.mkdir(parents=True, exist_ok=True)
            for p in (case.sql, case.companion(".base.sql"), case.companion(".patch")):
                if p.exists():
                    shutil.copyfile(p, keep / p.name)
            (keep / "diff.log").write_text(out[:20000])
        log("caught %d by %s (%s)" % (m, case.source, case.name))

    def open(self):
        """Targets still worth working on."""
        return [m for m in self.spent if m not in self.caught and self.spent[m] < self.per_mutant_s]

    def round(self, cases, jobs):
        with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
            lines = list(pool.map(self.probe, cases))
        total = collections.Counter(c.source for c in cases)
        queues = {}
        for m in self.open():
            by_source = collections.defaultdict(list)
            for c, ls in zip(cases, lines):
                if m in ls:
                    by_source[c.source].append(c)
            self.reachers[m] += sum(map(len, by_source.values()))
            order = sorted(by_source, key=lambda s: -len(by_source[s]) / total[s])
            if order:
                queues[m] = collections.deque(interleave([by_source[s] for s in order]))
        ring = collections.deque(queues)  # one attempt for each mutant in turn

        def next_task():
            with self.lock:
                while ring and time.monotonic() < self.deadline:
                    m = ring[0]
                    if m in self.caught or self.spent[m] >= self.per_mutant_s or not queues[m]:
                        ring.popleft()
                        continue
                    ring.rotate(-1)
                    return m, queues[m].popleft()
                return None

        def worker(_):
            for task in iter(next_task, None):
                self.attempt(*task)

        with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
            list(pool.map(worker, range(jobs)))


# ----------------------------------------------------------------
def write_results(results, targets, ids, why, measure):
    rows = ["id\tarea\tresult\tsource\tcases tried\tcase\tnote"]
    for i in ids:
        area = targets.get(i, {}).get("module", "?")
        source, name = measure.caught.get(i, ("-", "-"))
        if i in why:
            state, text = "not caught", "NOT PLANTED, not measured: " + why[i]
        else:
            state = "caught" if i in measure.caught else "not caught"
            if i in measure.caught:
                text = ""
            elif not measure.reachers[i]:
                text = "no SAME case executed the line"
            elif measure.spent[i] >= measure.per_mutant_s:
                text = "per-mutant budget used up; %d cases execute the line" % measure.reachers[i]
            else:
                text = "no difference; %d cases execute the line" % measure.reachers[i]
        rows.append("\t".join([str(i), area, state, source, str(measure.tried.get(i, 0)), name,
                               " ".join(text.split())]))
    (results / "strength.tsv").write_text("\n".join(rows) + "\n")
    lines = ["cases without a mutant: %s" % dict(measure.verdicts)]
    lines += ["  %s %s: %d" % (s, v, n) for (s, v), n in sorted(measure.per_source.items())]
    (results / "strength-notes.md").write_text("\n".join(["```"] + lines + NOTES + ["```"]) + "\n")


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    results = pathlib.Path(sys.argv[1]).resolve()
    results.mkdir(parents=True, exist_ok=True)
    cfg = json.loads((HERE / "strength.json").read_text())
    if os.environ.get("STRENGTH_BUDGET_S"):
        cfg["budget_s"] = float(os.environ["STRENGTH_BUDGET_S"])
    if os.environ.get("STRENGTH_PART"):  # "2/3": every third planted bug, from the second
        part, parts = map(int, os.environ["STRENGTH_PART"].split("/"))
        cfg["ids"] = cfg["ids"][part - 1::parts]
    deadline = T0 + cfg["budget_s"]
    jobs = int(os.environ.get("JOBS") or os.cpu_count() or 1)
    root = pathlib.Path(os.environ.get("QA_ROOT") or HERE.parents[1]).resolve()
    orig = os.environ.get("ORIG_SQLITE3")
    if not orig or not os.access(orig, os.X_OK):
        sys.exit("set ORIG_SQLITE3 to the original shell")
    orig = os.path.abspath(orig)

    catalog = {m["id"]: m for m in json.loads((root / "checks/oracle-strength/mutants.json").read_text())}
    ids = list(cfg["ids"])
    targets = {i: catalog[i] for i in ids if i in catalog}

    base = pathlib.Path(os.environ.get("RUNNER_TEMP") or tempfile.gettempdir()).resolve() / "diff-fuzz-strength"
    shutil.rmtree(base, ignore_errors=True)
    H, work, generated = base / "h", base / "work", base / "cases"
    for d in (base, work, generated):
        d.mkdir(parents=True)
    try:
        sqlite_src = os.environ.get("SQLITE_SRC")
        if not sqlite_src:
            rc, out = run(["bash", str(root / "ci/fetch_sqlite_src.sh")], 900)
            if rc == 0:
                sqlite_src = out.strip().splitlines()[-1]
            else:
                note("no upstream source tree: " + out[-500:])
        copy_harness(root, H)
        why = build(root, H, base, targets, deadline)
        why.update({i: "not in mutants.json" for i in ids if i not in catalog})
        planted = [i for i in ids if i not in why]
        for i in ids:
            if i in why:
                note("not planted: %d %s" % (i, why[i]))

        # (a mutant that loops while printing must not fill the disk)
        soft, hard = resource.getrlimit(resource.RLIMIT_FSIZE)
        cap = FILE_CAP
        if soft != resource.RLIM_INFINITY:
            cap = min(cap, soft)
        resource.setrlimit(resource.RLIMIT_FSIZE, (cap, hard))

        env = dict(os.environ, QA_ROOT=str(H), ORIG_SQLITE3=orig, OX_SQLITE3=str(H / "build/ox/sqlite3"))
        for k in ("QA_MUTANT", "QA_REACH", "QA_REACH_ALL", "GITHUB_STEP_SUMMARY"):
            env.pop(k, None)
        if sqlite_src:
            env["SQLITE_SRC"] = sqlite_src
        sources = Sources(H, generated, env)
        if not sources.failures:
            sys.exit("no sources in %s/sources" % CHECK)
        log("%d of %d targets planted; sources: %s" % (len(planted), len(ids), " ".join(sources.failures)))
        measure = Measure(H / ".agents/skills/ox-sqlite-qa/scripts/diff_run.sh", env, work, results,
                          planted, cfg["per_mutant_s"], deadline)
        write_results(results, targets, ids, why, measure)

        seed = cfg.get("seed", 1)
        while measure.open() and time.monotonic() < deadline:
            cases = sources.generate(seed, cfg.get("count", 100), jobs, deadline)
            if not cases:
                note("the sources give no new cases")
                break
            measure.round(cases, jobs)
            write_results(results, targets, ids, why, measure)
            log("round of seed %d: %d new cases, caught %d of %d; %s" % (
                seed, len(cases), len(measure.caught), len(planted), dict(measure.verdicts)))
            for case in cases:  # keep the disk small
                for p in (case.companion(".db"), case.sql):
                    if p.exists():
                        p.unlink()
            seed += 1
        if time.monotonic() >= deadline:
            note("the budget of %d s ran out" % cfg["budget_s"])
        write_results(results, targets, ids, why, measure)

        print((results / "strength.tsv").read_text())
        unplanted = [i for i in ids if i in why]
        print("strength: caught %d of %d%s" % (
            len(measure.caught), len(planted),
            " (not planted, not measured: %s)" % " ".join(map(str, unplanted)) if unplanted else ""), flush=True)
        if not measure.verdicts["SAME"]:
            sys.exit("no case was SAME without a mutant: nothing was measured")
        if not measure.ever_reached:
            sys.exit("no case recorded any mutated line: the reach record is broken")
        silent = sorted(n for n, k in sources.gave.items() if not k)
        if silent:
            sys.exit("HARNESS FAILURE: no case from source %s (see strength-notes.md)" % ", ".join(silent))
    finally:
        shutil.rmtree(base, ignore_errors=True)


if __name__ == "__main__":
    main()
