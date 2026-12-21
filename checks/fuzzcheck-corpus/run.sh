#!/usr/bin/env bash
# Check 2b (fuzzcheck corpus + synthetic corrupted DBs):
#   1. Build ox-sqlite with -C overflow-checks=on -C debug-assertions=on (ox-checked).
#   2. Extract malformed DBs (db.dbcontent) and SQL scripts (xsql.sqltext) from
#      SQLite 3.55.0's own test/fuzzdata*.db + test/dbfuzz2-seed1.db.
#   3. Generate 300 deterministic bit-flipped / truncated DB mutants from 3 base DBs.
#   4. Run every case on ORIG_SQLITE3 (twice to skip flaky), OX_SQLITE3 (release),
#      and ox-checked, classifying PANIC, HANG, DIFF, FLAKY, SAME.
# Exit 0 when the check completed (findings go into RESULTS_DIR).
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR/findings"
work=$(mktemp -d)
cleanup() {
  chmod -R u+rwX "$work" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

echo "=== Step 1: build overflow-checked + debug-assertions ox-sqlite driver ==="
oxsrc=$("$root/ci/fetch_ox_src.sh") || { echo "failed to fetch ox-sqlite source" >&2; exit 2; }
. "$root/ci/versions.env"   # (after the fetch: OX_CRATE_DIR follows the checkout's layout)
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR") || { echo "missing ox-sqlite crate" >&2; exit 2; }
cp -r "$root/ci/qa-shell" "$work/qa-shell-checked"
cat >>"$work/qa-shell-checked/Cargo.toml" <<EOF

[dependencies]
ox-sqlite = { path = "$ox_crate" }
EOF
RUSTFLAGS="-C overflow-checks=on -C debug-assertions=on" \
  CARGO_TARGET_DIR="$work/target" \
  cargo build --release --manifest-path "$work/qa-shell-checked/Cargo.toml" --features ox \
  || { echo "failed to build checked ox-sqlite driver" >&2; exit 2; }
cp "$work/target/release/qa-shell" "$work/ox-checked"
chmod +x "$work/ox-checked"

echo "=== Step 2: fetch SQLite 3.55.0 source tree ==="
sqlite_src=$("$root/ci/fetch_sqlite_src.sh") || { echo "failed to fetch sqlite source" >&2; exit 2; }

echo "=== Step 3: run fuzzdata DBs, fuzzdata SQL scripts, and 300 corrupted DB mutants ==="
python3 - "$sqlite_src/test" "$ORIG_SQLITE3" "$OX_SQLITE3" "$work/ox-checked" "$work" "$RESULTS_DIR" <<'PY'
import concurrent.futures
import glob
import os
import pathlib
import random
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time

test_dir = pathlib.Path(sys.argv[1])
orig_bin = sys.argv[2]
ox_bin = sys.argv[3]
chk_bin = sys.argv[4]
work_dir = pathlib.Path(sys.argv[5])
results_dir = pathlib.Path(sys.argv[6])
findings_dir = results_dir / "findings"

TIMEOUT_SEC = 5
MAX_DB_SAMPLES = 250
MAX_SQL_SAMPLES = 400
MAX_SYNTH_MUTANTS = 300
MAX_SAVED_FINDINGS = 50

NONDET_RE = re.compile(
    r"random\s*\(|randomblob\s*\(|'now'|compile_options|sqlite_compileoption|localtime|sqlite_source_id|sqlite_version|current_time|current_date|current_timestamp|changes\s*\(|total_changes|sleep\s*\(",
    re.I,
)
PANIC_RE = re.compile(r"panicked at|overflow|SIGABRT|stack overflow|attempt to ", re.I)

DB_PROBE_SQL = (
    "PRAGMA integrity_check;\n"
    "SELECT count(*) FROM sqlite_schema;\n"
    "SELECT name, type FROM sqlite_schema ORDER BY rowid;\n"
    "VACUUM;\n"
)
SYNTH_PROBE_SQL = (
    "PRAGMA integrity_check;\n"
    "SELECT * FROM sqlite_schema;\n"
    "SELECT count(*) FROM t;\n"
    "VACUUM;\n"
)

def run_one(binary, db_bytes, sql_data):
    with tempfile.TemporaryDirectory(dir=work_dir) as td:
        db_path = pathlib.Path(td) / "test.db"
        if db_bytes is not None:
            db_path.write_bytes(db_bytes)
        inp = sql_data if isinstance(sql_data, (bytes, bytearray)) else sql_data.encode("utf-8", errors="replace")
        t0 = time.monotonic()
        try:
            p = subprocess.run(
                [binary, "-batch", "test.db"],
                input=inp,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                cwd=td,
                timeout=TIMEOUT_SEC,
            )
            elapsed = time.monotonic() - t0
            return (p.returncode, p.stdout, p.stderr, elapsed, False)
        except subprocess.TimeoutExpired:
            return (124, b"", b"<TIMEOUT>", time.monotonic() - t0, True)

def is_panic(rc, err_bytes):
    if rc in (101, 134, 139, -6, -11):
        return True
    err_s = err_bytes.decode("utf-8", errors="replace")
    return bool(PANIC_RE.search(err_s))

def same_res(a, b):
    return a[0] == b[0] and a[1] == b[1] and a[2] == b[2] and a[4] == b[4]

def sig_of(kind, mode, res_o, res_x):
    err_x = res_x[2].decode("utf-8", errors="replace").splitlines()
    first = err_x[0][:100] if err_x else f"rc={res_o[0]}->{res_x[0]}"
    first = re.sub(r"line \d+", "line N", first)
    first = re.sub(r"\d+", "N", first) if kind == "DIFF" and "out of memory" not in first else first
    return (kind, mode, first)

def even_sample(items, limit):
    if len(items) <= limit:
        return items
    step = len(items) / limit
    return [items[int(i * step)] for i in range(limit)]

def extract_fuzzdata():
    db_items = []
    sql_items = []
    dbfuzz2 = test_dir / "dbfuzz2-seed1.db"
    if dbfuzz2.is_file():
        db_items.append(("dbfuzz2-seed1.db", dbfuzz2.read_bytes()))
    db_sources = []
    sql_sources = []
    for p in sorted(test_dir.glob("fuzzdata*.db")):
        con = sqlite3.connect(f"file:{p}?mode=ro", uri=True)
        con.text_factory = bytes
        try:
            tabs = {r[0].decode("utf-8", errors="replace") if isinstance(r[0], bytes) else r[0]
                    for r in con.execute("SELECT name FROM sqlite_master WHERE type='table'")}
            if "db" in tabs:
                rows = con.execute("SELECT dbid, dbcontent FROM db WHERE dbcontent IS NOT NULL AND length(dbcontent) > 0 ORDER BY dbid").fetchall()
                if rows:
                    db_sources.append((p.name, rows))
            if "xsql" in tabs:
                rows = con.execute("SELECT sqlid, sqltext FROM xsql WHERE sqltext IS NOT NULL AND length(sqltext) BETWEEN 1 AND 32768 ORDER BY sqlid").fetchall()
                kept = []
                for sid, raw in rows:
                    raw_b = raw if isinstance(raw, (bytes, bytearray)) else str(raw).encode("utf-8", errors="replace")
                    txt_s = raw_b.decode("utf-8", errors="replace")
                    if not NONDET_RE.search(txt_s):
                        kept.append((sid, bytes(raw_b)))
                if kept:
                    sql_sources.append((p.name, kept))
        finally:
            con.close()
    if db_sources:
        per = max(1, (MAX_DB_SAMPLES - len(db_items)) // len(db_sources))
        for fname, rows in db_sources:
            for dbid, blob in even_sample(rows, per):
                db_items.append((f"{fname}:db#{dbid}", bytes(blob)))
    if sql_sources:
        per = max(1, MAX_SQL_SAMPLES // len(sql_sources))
        for fname, rows in sql_sources:
            for sid, txt in even_sample(rows, per):
                sql_items.append((f"{fname}:xsql#{sid}", txt))
    return db_items, sql_items

def build_base_dbs():
    specs = [
        ("base_btree", """PRAGMA page_size=1024;
CREATE TABLE t(id INTEGER PRIMARY KEY, k TEXT, v INTEGER, b BLOB);
CREATE INDEX idx_k ON t(k);
CREATE TABLE log(id INTEGER PRIMARY KEY, msg TEXT);
CREATE TRIGGER tr AFTER INSERT ON t BEGIN INSERT INTO log(msg) VALUES (NEW.k); END;
CREATE VIEW vt AS SELECT k, v FROM t WHERE v > 5;
WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<=40)
INSERT INTO t SELECT n, printf('k%03d', n), n, CASE WHEN n%7=0 THEN zeroblob(1500) ELSE zeroblob(50) END FROM c;
DELETE FROM t WHERE id % 5 = 0;"""),
        ("base_wr_fts_rt", """PRAGMA page_size=4096;
CREATE TABLE t(a INT, b TEXT, PRIMARY KEY(a, b)) WITHOUT ROWID;
WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<=50)
INSERT INTO t SELECT n, printf('w%04d', n) FROM c;
CREATE TABLE st(id INT PRIMARY KEY, s TEXT) STRICT;
INSERT INTO st VALUES (1, 'ok'),(2, 'strict');
CREATE VIRTUAL TABLE f USING fts5(body);
INSERT INTO f VALUES ('hello safe rust sqlite'),('btree pager wal');
CREATE VIRTUAL TABLE r USING rtree(id, x0, x1, y0, y1);
INSERT INTO r VALUES (1, 0, 10, 0, 10),(2, 5, 15, 5, 15);"""),
        ("base_autovac", """PRAGMA page_size=512;
PRAGMA auto_vacuum=FULL;
PRAGMA journal_mode=WAL;
CREATE TABLE t(id INTEGER PRIMARY KEY, p BLOB);
WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<=30)
INSERT INTO t SELECT n, zeroblob(600) FROM c;
DELETE FROM t WHERE id % 2 = 0;
PRAGMA wal_checkpoint(TRUNCATE);
PRAGMA journal_mode=DELETE;"""),
    ]
    out = []
    for name, sql in specs:
        with tempfile.TemporaryDirectory(dir=work_dir) as td:
            p = subprocess.run(
                [orig_bin, "-batch", "base.db"],
                input=sql.encode("utf-8"),
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                cwd=td,
                timeout=30,
            )
            db_path = pathlib.Path(td) / "base.db"
            if p.returncode == 0 and db_path.is_file():
                out.append((name, db_path.read_bytes()))
            else:
                print(f"WARN: failed to build {name}: rc={p.returncode} err={p.stderr.decode(errors='replace')}", flush=True)
    return out

def make_synthetic_mutants(bases):
    rng = random.Random(20261221)
    muts = []
    for i in range(MAX_SYNTH_MUTANTS):
        bname, bdata = bases[i % len(bases)]
        buf = bytearray(bdata)
        mode = i % 5
        if mode == 0:
            # Flip 1-3 bytes in 100-byte SQLite header
            for _ in range(rng.randint(1, 3)):
                pos = rng.randrange(0, min(100, len(buf)))
                buf[pos] ^= rng.randint(1, 255)
            tag = "hdr"
        elif mode == 1:
            # Flip 1-4 bytes anywhere (page headers, cell ptrs, varints, overflow links)
            for _ in range(rng.randint(1, 4)):
                pos = rng.randrange(0, len(buf))
                buf[pos] = rng.randrange(0, 256)
            tag = "flip"
        elif mode == 2:
            # Zero out a slice (4-64 bytes)
            pos = rng.randrange(0, max(1, len(buf) - 64))
            ln = rng.randint(4, 64)
            buf[pos:pos + ln] = b"\x00" * ln
            tag = "zero"
        elif mode == 3:
            # Truncate at a random offset
            cut = rng.randint(1, max(1, len(buf) - 1))
            buf = buf[:cut]
            tag = f"trunc{cut}"
        else:
            # Extreme byte overwrite (0xFF)
            pos = rng.randrange(0, max(1, len(buf) - 16))
            ln = rng.randint(1, 16)
            buf[pos:pos + ln] = b"\xff" * ln
            tag = "ff"
        muts.append((f"synth_{bname}_{i:03d}_{tag}", bytes(buf)))
    return muts

db_items, sql_items = extract_fuzzdata()
bases = build_base_dbs()
synth_items = make_synthetic_mutants(bases) if bases else []
print(f"extracted: fuzz_dbs={len(db_items)} fuzz_sql={len(sql_items)} synth_mutants={len(synth_items)}", flush=True)

tasks = []
for label, blob in db_items:
    tasks.append(("fuzz_db", label, blob, DB_PROBE_SQL))
for label, txt in sql_items:
    tasks.append(("fuzz_sql", label, None, txt))
for label, blob in synth_items:
    tasks.append(("synth_db", label, blob, SYNTH_PROBE_SQL))

lock = threading.Lock()
counts = {}
seen_sigs = set()
saved = 0
findings_rows = []

def process_task(task):
    global saved
    group, label, blob, sql_text = task
    o1 = run_one(orig_bin, blob, sql_text)
    if o1[4]:
        return (group, "ORIG_TIMEOUT", label, o1, None, None)
    o2 = run_one(orig_bin, blob, sql_text)
    if not same_res(o1, o2):
        return (group, "FLAKY", label, o1, o2, None)
    rx = run_one(ox_bin, blob, sql_text)
    rc_chk = run_one(chk_bin, blob, sql_text)

    verdict = "SAME"
    bad_mode = None
    bad_res = None
    for mname, r in (("release", rx), ("checked", rc_chk)):
        if is_panic(r[0], r[2]):
            verdict, bad_mode, bad_res = "PANIC", mname, r
            break
        if r[4] and o1[3] < 2.0:
            verdict, bad_mode, bad_res = "HANG", mname, r
            break
        if not same_res(o1, r):
            if verdict == "SAME":
                verdict, bad_mode, bad_res = "DIFF", mname, r

    if verdict != "SAME":
        sig = sig_of(verdict, bad_mode, o1, bad_res)
        with lock:
            if sig not in seen_sigs and saved < MAX_SAVED_FINDINGS:
                seen_sigs.add(sig)
                saved += 1
                stem = re.sub(r"[^A-Za-z0-9_.-]+", "_", f"{saved:02d}_{verdict}_{group}_{label}")[:90]
                log_p = findings_dir / f"{stem}.log"
                sql_p = findings_dir / f"{stem}.sql"
                if isinstance(sql_text, (bytes, bytearray)):
                    sql_p.write_bytes(sql_text)
                else:
                    sql_p.write_text(sql_text, encoding="utf-8", errors="replace")
                if blob is not None:
                    (findings_dir / f"{stem}.db").write_bytes(blob)
                log_p.write_text(
                    f"group={group} label={label} verdict={verdict} mode={bad_mode}\n"
                    f"sig={sig}\n"
                    f"--- ORIG rc={o1[0]} elapsed={o1[3]:.3f}s timeout={o1[4]} ---\n"
                    f"STDOUT:\n{o1[1][:4096].decode('utf-8', errors='replace')}\n"
                    f"STDERR:\n{o1[2][:4096].decode('utf-8', errors='replace')}\n"
                    f"--- OX({bad_mode}) rc={bad_res[0]} elapsed={bad_res[3]:.3f}s timeout={bad_res[4]} ---\n"
                    f"STDOUT:\n{bad_res[1][:4096].decode('utf-8', errors='replace')}\n"
                    f"STDERR:\n{bad_res[2][:4096].decode('utf-8', errors='replace')}\n",
                    encoding="utf-8",
                )
            findings_rows.append((group, verdict, bad_mode, label, sig[2]))
    return (group, verdict, label, o1, rx, rc_chk)

workers = max(2, os.cpu_count() or 2)
with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as ex:
    for group, verdict, label, *_ in ex.map(process_task, tasks):
        k = (group, verdict)
        counts[k] = counts.get(k, 0) + 1

with (results_dir / "findings.tsv").open("w", encoding="utf-8") as fh:
    fh.write("group\tverdict\tmode\tlabel\tsignature\n")
    for row in findings_rows:
        fh.write("\t".join(str(x).replace("\t", " ").replace("\n", " ") for x in row) + "\n")

lines = []
for g in ("fuzz_db", "fuzz_sql", "synth_db"):
    parts = [f"{v}={counts.get((g, v), 0)}" for v in ("SAME", "DIFF", "PANIC", "HANG", "FLAKY", "ORIG_TIMEOUT")]
    lines.append(f"{g}: " + " ".join(parts))
lines.append(f"distinct_saved_findings={saved} total_non_same={len(findings_rows)}")
summary = "\n".join(lines) + "\n"
(results_dir / "summary.txt").write_text(summary, encoding="utf-8")
print(summary, end="", flush=True)
PY
exit $?
