#!/usr/bin/env python3
"""Crash recovery, both engines. Usage: crash_run.py SCENARIO_DIR RESULTS_DIR [NAME...]

A scenario is NAME.sql (the writer) and NAME.after.sql (the reader). The writer
runs NAME.sql on test.db and is then killed with SIGKILL while it still waits for
input, so nothing is closed, rolled back or checkpointed. The reader is a new
process on a copy of the files left behind. All four writer/reader engine pairs
are compared with original writing and original reading (its standard output,
standard error and exit code, and the writer's standard error). The bytes of the
journal and WAL files are not compared: their headers hold random numbers.
Env: ORIG_SQLITE3, OX_SQLITE3.
"""
import hashlib
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import threading
import time

MARKER = "qa-written.marker"


def feed(pipe, data):
    try:
        pipe.write(data)
        pipe.flush()
    except OSError:  # the writer is gone
        pass


def write(binary, sql, folder):
    """Run the writer until it has executed everything, then kill it. Returns its stderr."""
    err = folder / ".writer.err"
    with open(err, "wb") as errf:
        p = subprocess.Popen([binary, "-batch", "test.db"], cwd=folder, stdin=subprocess.PIPE,
                             stdout=subprocess.DEVNULL, stderr=errf)
        # (opening an attached file creates it, so it appears once every line before has run;
        # written from a thread: a hung writer stops reading, and the limit below must still apply)
        data = sql.rstrip(b"\n") + b"\nATTACH '" + MARKER.encode() + b"' AS qa_written;\n"
        feeder = threading.Thread(target=feed, args=(p.stdin, data), daemon=True)
        feeder.start()
        end = time.monotonic() + 30
        status = "killed"
        while not (folder / MARKER).exists():
            if p.poll() is not None:
                status = "writer exited %d before the end" % p.returncode
                break
            if time.monotonic() > end:
                status = "writer did not finish in 30 s"
                break
            time.sleep(0.01)
        p.kill()
        p.wait()
        feeder.join(5)
        if not feeder.is_alive():
            try:
                p.stdin.close()
            except OSError:
                pass
    text = err.read_bytes()
    err.unlink()
    (folder / MARKER).unlink(missing_ok=True)
    return status.encode() + b"\n" + text


def read(binary, sql, folder):
    try:
        p = subprocess.run([binary, "-batch", "test.db"], cwd=folder, input=sql, capture_output=True, timeout=20)
    except subprocess.TimeoutExpired:
        return b"reader timeout\n"
    return b"rc=%d\n--- out\n%s--- err\n%s" % (p.returncode, p.stdout, p.stderr)


# What ox-sqlite's document (docs/ox-rusqlite.md, "Other SQLite programs on Linux") tells who
# wants to use a killed program's file with another SQLite program, word for word. Since
# 0.2.27 a folder with the crate's own journal in it is in the place of the journal.
DOCUMENTED = """
rmdir app.db-journal
mv app.db-journal/* app.db-hot && rm -d app.db-journal && mv app.db-hot app.db-journal
rmdir "$(readlink app.db-journal)" && rm app.db-journal
"""


def as_documented(folder):
    """Each of the three does nothing where it does not fit, so their exit codes say nothing."""
    subprocess.run(["sh", "-c", DOCUMENTED.replace("app.db", "test.db")], cwd=folder,
                   stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def one(shells, writer, reader, sql, after, without_journal=False):
    with tempfile.TemporaryDirectory() as tmp:
        first, second = pathlib.Path(tmp) / "w", pathlib.Path(tmp) / "r"
        first.mkdir()
        werr = write(shells[writer], sql, first)
        # (links as links: a kill can leave one in the place of the journal)
        shutil.copytree(first, second, symlinks=True)
        if reader != "ox":
            as_documented(second)
        if without_journal:
            (second / "test.db-journal").unlink(missing_ok=True)
        return b"--- writer\n" + werr + b"--- reader\n" + read(shells[reader], after, second)


def main(argv):
    scenarios, results = pathlib.Path(argv[0]), pathlib.Path(argv[1])
    results.mkdir(parents=True, exist_ok=True)
    shells = {"orig": os.environ["ORIG_SQLITE3"], "ox": os.environ["OX_SQLITE3"]}
    names = argv[2:] or sorted(p.name[:-4] for p in scenarios.glob("*.sql") if not p.name.endswith(".after.sql"))
    rows = []
    for name in names:
        sql = (scenarios / (name + ".sql")).read_bytes()
        after = (scenarios / (name + ".after.sql")).read_bytes()
        expected = one(shells, "orig", "orig", sql, after)
        if one(shells, "orig", "orig", sql, after) != expected:
            rows.append(("FLAKY", name, "orig-orig", ""))
            continue
        # Two controls: the writer was killed after its last line, and a scenario about a journal
        # that has to be rolled back really leaves one (without it the original reads something else).
        if not expected.startswith(b"--- writer\nkilled\n"):
            rows.append(("ERROR", name, "orig-orig", "the writer did not get to its end"))
            continue
        if name.startswith("hot-journal") and one(shells, "orig", "orig", sql, after, True) == expected:
            rows.append(("ERROR", name, "orig-orig", "the journal is not needed"))
            continue
        for writer, reader in (("orig", "ox"), ("ox", "orig"), ("ox", "ox")):
            got = one(shells, writer, reader, sql, after)
            if got == expected:
                rows.append(("SAME", name, writer + "-" + reader, ""))
            else:
                rows.append(("DIFF", name, writer + "-" + reader, hashlib.sha256(got).hexdigest()[:12]))
                (results / ("%s.%s-%s.log" % (name, writer, reader))).write_bytes(
                    b"=== expected (original writes, original reads)\n" + expected[:4000] +
                    b"\n=== actual (%s writes, %s reads)\n" % (writer.encode(), reader.encode()) + got[:4000])
    with open(results / "crash.tsv", "w") as f:
        for r in rows:
            f.write("\t".join(r) + "\n")
    print("crash recovery: %d scenarios, %s" % (len(names), {s: sum(r[0] == s for r in rows) for s in ("SAME", "DIFF", "FLAKY", "ERROR")}))
    for r in rows:
        if r[0] != "SAME":
            print("\t".join(r))
    return 1 if any(r[0] != "SAME" for r in rows) else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
