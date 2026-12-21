#!/usr/bin/env bash
# Check 5 (faults-and-scale):
#   1. >1 GiB (pending-byte page) & >2 GiB scale + churn + bidirectional cross-check (fs-probe).
#   2. All 8 page sizes x 3 auto_vacuum modes, 1000-column table, deep B-tree, 80 MB VACUUM.
#   3. sqlite3_hard_heap_limit64 OOM sweep across 6 workloads x 12 tight budgets (fs-probe).
#   4. Disk-full ENOSPC (tiny tmpfs when mountable) and RLIMIT_FSIZE (EFBIG) recovery.
#   5. Hot-journal crash recovery + corrupted journals, WAL crash + 150 corrupted -wal mutants,
#      and PRAGMA mmap_size parity.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR/findings"
work=$(mktemp -d)
cleanup() {
  if [ -d "$work/tinyfs" ]; then
    sudo -n umount "$work/tinyfs" 2>/dev/null || true
  fi
  chmod -R u+rwX "$work" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

echo "=== Step 1: build dual-engine fs-probe ==="
oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"   # (after the fetch: OX_CRATE_DIR follows the checkout's layout)
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
cp -r "$here/probe" "$work/probe"
cat >>"$work/probe/Cargo.toml" <<EOF

[dependencies]
ox-sqlite = { path = "$ox_crate" }
EOF
QA_ORIG_LIB_DIR="$root/build/orig" \
  CARGO_TARGET_DIR="$work/target" \
  cargo build --release --manifest-path "$work/probe/Cargo.toml"
cp "$work/target/release/fs-probe" "$work/fs-probe"
chmod +x "$work/fs-probe"

free_mb=$(df -BM --output=avail "$work" | tail -n 1 | tr -dc '0-9')
echo "free_disk_mb=${free_mb:-0}"

echo "=== Step 2: Part 1A (>1 GiB pending-byte page + churn + cross-check) ==="
mkdir -p "$work/scale1g" "$work/scale2g" "$work/oom"
"$work/fs-probe" --mode scale-1g --work-dir "$work/scale1g" --results-dir "$RESULTS_DIR"
rm -rf "$work/scale1g"

echo "=== Step 3: Part 1B (>2 GiB ox write + orig readonly integrity_check) ==="
if [ "${free_mb:-0}" -ge 4500 ]; then
  "$work/fs-probe" --mode scale-2g --work-dir "$work/scale2g" --results-dir "$RESULTS_DIR"
else
  echo "SKIP scale-2g: free_mb=${free_mb:-0} < 4500"
  printf 'stage\tverdict\torig_info\tox_info\nscale_2g\tSKIP\t-\tfree_mb=%s\n' "${free_mb:-0}" >"$RESULTS_DIR/scale_2g.tsv"
fi
rm -rf "$work/scale2g"

echo "=== Step 3b: Part 1C (>4.3 GiB ox write crossing u32::MAX + orig readonly integrity_check) ==="
mkdir -p "$work/scale4g"
if [ "${free_mb:-0}" -ge 7000 ]; then
  "$work/fs-probe" --mode scale-4g --work-dir "$work/scale4g" --results-dir "$RESULTS_DIR"
else
  echo "SKIP scale-4g: free_mb=${free_mb:-0} < 7000"
  printf 'stage\tverdict\torig_info\tox_info\nscale_4g\tSKIP\t-\tfree_mb=%s\n' "${free_mb:-0}" >"$RESULTS_DIR/scale_4g.tsv"
fi
rm -rf "$work/scale4g"

echo "=== Step 4: Part 3 (sqlite3_hard_heap_limit64 OOM sweep) ==="
"$work/fs-probe" --mode oom-sweep --work-dir "$work/oom" --results-dir "$RESULTS_DIR"
rm -rf "$work/oom"

tinyfs_mounted=0
mkdir -p "$work/tinyfs"
if sudo -n mount -t tmpfs -o size=512K tmpfs "$work/tinyfs" 2>/dev/null; then
  sudo -n chmod 1777 "$work/tinyfs" 2>/dev/null || true
  tinyfs_mounted=1
fi
echo "tinyfs_mounted=$tinyfs_mounted"

echo "=== Step 5: Parts 2, 4, and 5 (page sizes, 80MB VACUUM, ENOSPC/EFBIG, crash/WAL/mmap) ==="
python3 - "$ORIG_SQLITE3" "$OX_SQLITE3" "$work" "$RESULTS_DIR" "$tinyfs_mounted" <<'PY'
import hashlib
import os
import pathlib
import random
import re
import resource
import shutil
import signal
import sqlite3
import struct
import subprocess
import sys
import tempfile

orig_bin = sys.argv[1]
ox_bin = sys.argv[2]
work_dir = pathlib.Path(sys.argv[3])
results_dir = pathlib.Path(sys.argv[4])
tinyfs_mounted = sys.argv[5] == "1"
findings_dir = results_dir / "findings"
findings_dir.mkdir(parents=True, exist_ok=True)

PANIC_RE = re.compile(r"panicked at|overflow|SIGABRT|stack overflow|attempt to ", re.I)
saved_findings = 0
all_findings = []

def save_finding(name, body):
    global saved_findings
    all_findings.append((name, body.splitlines()[0][:140] if body else ""))
    if saved_findings < 50:
        saved_findings += 1
        stem = re.sub(r"[^A-Za-z0-9_.-]+", "_", f"{saved_findings:02d}_{name}")[:90]
        (findings_dir / f"{stem}.log").write_text(body, encoding="utf-8", errors="replace")

def run_cli(binary, cwd, db_name, sql_text, timeout=180, fsize_limit=None):
    def preexec():
        signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
        if fsize_limit is not None:
            resource.setrlimit(resource.RLIMIT_FSIZE, (fsize_limit, fsize_limit))
    try:
        p = subprocess.run(
            [binary, "-batch", db_name],
            input=sql_text.encode("utf-8"),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            cwd=cwd,
            timeout=timeout,
            preexec_fn=preexec if fsize_limit is not None else None,
        )
        return (p.returncode, p.stdout, p.stderr, False)
    except subprocess.TimeoutExpired:
        return (124, b"", b"<TIMEOUT>", True)

def is_panic(rc, err_b):
    if rc in (101, 134, 139, -6, -11):
        return True
    return bool(PANIC_RE.search(err_b.decode("utf-8", errors="replace")))

def sha256_file(p):
    h = hashlib.sha256()
    with open(p, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()

def copy_db_set(src_dir, dst_dir, name="test.db"):
    for suf in ("", "-wal", "-shm", "-journal"):
        s = src_dir / (name + suf)
        d = dst_dir / (name + suf)
        if s.is_file():
            shutil.copy2(s, d)

# ---------- Part 2: page sizes, auto_vacuum, 1000-col, deep B-tree, 80MB VACUUM ----------
p2_rows = []

def run_pair_db_test(case_name, build_sql, check_sql, timeout=180, require_exact_bytes=True):
    with tempfile.TemporaryDirectory(dir=work_dir) as td:
        d_o = pathlib.Path(td) / "o"
        d_x = pathlib.Path(td) / "x"
        d_o.mkdir()
        d_x.mkdir()
        ro = run_cli(orig_bin, d_o, "t.db", build_sql, timeout=timeout)
        rx = run_cli(ox_bin, d_x, "t.db", build_sql, timeout=timeout)
        if is_panic(rx[0], rx[2]):
            save_finding(f"p2_{case_name}_panic", f"case={case_name} PANIC rc={rx[0]}\nERR={rx[2].decode(errors='replace')}\n")
            p2_rows.append((case_name, "PANIC", f"rc={ro[0]}", f"rc={rx[0]}"))
            return
        if ro != rx:
            save_finding(
                f"p2_{case_name}_build_diff",
                f"case={case_name} build DIFF\nORIG rc={ro[0]} out={ro[1][:500]!r} err={ro[2][:500]!r}\nOX rc={rx[0]} out={rx[1][:500]!r} err={rx[2][:500]!r}\n",
            )
            p2_rows.append((case_name, "DIFF", f"rc={ro[0]}", f"rc={rx[0]}"))
            return
        if ro[0] != 0:
            p2_rows.append((case_name, "SAME_ERR", f"rc={ro[0]}", f"rc={rx[0]}"))
            return
        db_o = d_o / "t.db"
        db_x = d_x / "t.db"
        sha_o = sha256_file(db_o)
        sha_x = sha256_file(db_x)
        # Cross-checks (copy so readonly check doesn't disturb original)
        co = run_cli(orig_bin, d_x, "t.db", check_sql, timeout=timeout)
        cx = run_cli(ox_bin, d_o, "t.db", check_sql, timeout=timeout)
        oo = run_cli(orig_bin, d_o, "t.db", check_sql, timeout=timeout)
        if co != oo or cx != oo:
            save_finding(
                f"p2_{case_name}_xdiff",
                f"case={case_name} XDIFF\nOO rc={oo[0]} out={oo[1][:500]!r} err={oo[2][:500]!r}\n"
                f"ORIG_reads_OX rc={co[0]} out={co[1][:500]!r} err={co[2][:500]!r}\n"
                f"OX_reads_ORIG rc={cx[0]} out={cx[1][:500]!r} err={cx[2][:500]!r}\n",
            )
            p2_rows.append((case_name, "XDIFF", sha_o[:12], sha_x[:12]))
            return
        if require_exact_bytes and sha_o != sha_x:
            save_finding(
                f"p2_{case_name}_bytes_diff",
                f"case={case_name} DB bytes differ sha_o={sha_o} sha_x={sha_x} sz_o={db_o.stat().st_size} sz_x={db_x.stat().st_size}\n",
            )
            p2_rows.append((case_name, "BYTES_DIFF", f"{db_o.stat().st_size}:{sha_o[:12]}", f"{db_x.stat().st_size}:{sha_x[:12]}"))
            return
        p2_rows.append((case_name, "SAME", f"{db_o.stat().st_size}:{sha_o[:12]}", f"{db_x.stat().st_size}:{sha_x[:12]}"))

for ps in (512, 1024, 2048, 4096, 8192, 16384, 32768, 65536):
    blob_bytes = 2_000_000 if ps < 4096 else 4_000_000
    for av in ("NONE", "FULL", "INCREMENTAL"):
        build_sql = (
            f"PRAGMA page_size={ps};\n"
            f"PRAGMA auto_vacuum={av};\n"
            "PRAGMA synchronous=OFF;\n"
            "CREATE TABLE t(id INTEGER PRIMARY KEY, k TEXT, b BLOB);\n"
            "CREATE INDEX idx_k ON t(k);\n"
            "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<=120)\n"
            "INSERT INTO t SELECT n, printf('k%04d', n), zeroblob(CASE WHEN n%5=0 THEN 9000 ELSE 300 END) FROM c;\n"
            f"INSERT INTO t VALUES (1000, 'big', zeroblob({blob_bytes}));\n"
            "DELETE FROM t WHERE id % 3 = 0;\n"
            "PRAGMA incremental_vacuum(50);\n"
            "VACUUM;\n"
            "PRAGMA integrity_check;\n"
        )
        check_sql = "PRAGMA integrity_check;\nSELECT count(*), sum(id), sum(length(b)) FROM t;\n"
        run_pair_db_test(f"ps{ps}_av_{av}", build_sql, check_sql)

# 1000-column table
cols_def = ", ".join(f"c{i} INT" for i in range(1000))
vals_expr = ", ".join(f"n+{i}" for i in range(1000))
run_pair_db_test(
    "cols_1000",
    f"PRAGMA synchronous=OFF;\nCREATE TABLE w1000({cols_def});\n"
    f"WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM r WHERE n<=200)\n"
    f"INSERT INTO w1000 SELECT {vals_expr} FROM r;\n"
    "CREATE INDEX idx_w ON w1000(c0, c500, c999);\n"
    "SELECT count(*), sum(c0), sum(c500), sum(c999) FROM w1000;\n"
    "VACUUM;\nPRAGMA integrity_check;\n",
    "PRAGMA integrity_check;\nSELECT count(*), sum(c0), sum(c500), sum(c999) FROM w1000;\n",
)

# Deep B-tree (page_size=512, 15,000 rows, delete 80%, reinsert 4,000)
run_pair_db_test(
    "deep_btree_ps512",
    "PRAGMA page_size=512;\nPRAGMA synchronous=OFF;\n"
    "CREATE TABLE d(k TEXT PRIMARY KEY, v INT);\n"
    "BEGIN;\n"
    "WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM r WHERE n<=15000)\n"
    "INSERT INTO d SELECT printf('%0190d_%09d', (n*7919)%100000, n), n FROM r;\n"
    "COMMIT;\n"
    "DELETE FROM d WHERE v % 5 != 0;\n"
    "BEGIN;\n"
    "WITH RECURSIVE r(n) AS (SELECT 20001 UNION ALL SELECT n+1 FROM r WHERE n<=24000)\n"
    "INSERT INTO d SELECT printf('%0190d_%09d', (n*6271)%100000, n), n FROM r;\n"
    "COMMIT;\n"
    "PRAGMA integrity_check;\n",
    "PRAGMA integrity_check;\nSELECT count(*), sum(v) FROM d;\n",
    timeout=240,
)

# 80 MB DB VACUUM test
vac_80m_sql = (
    "PRAGMA page_size=4096;\nPRAGMA synchronous=OFF;\n"
    "CREATE TABLE v(id INTEGER PRIMARY KEY, p TEXT);\n"
    "BEGIN;\n"
    "WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM r WHERE n<=800)\n"
    "INSERT INTO v SELECT n, printf('%06d_', n) || replace(hex(zeroblob(49144)), '00', printf('%02X', (n*17)&255)) FROM r;\n"
    "COMMIT;\n"
    "DELETE FROM v WHERE id % 2 = 0;\n"
    "VACUUM;\n"
    "PRAGMA integrity_check;\n"
    "SELECT count(*), sum(length(p)) FROM v;\n"
)
run_pair_db_test(
    "vacuum_80mb",
    vac_80m_sql,
    "PRAGMA integrity_check;\nSELECT count(*), sum(length(p)) FROM v;\n",
    timeout=240,
)

with (results_dir / "part2_sizes.tsv").open("w", encoding="utf-8") as fh:
    fh.write("case\tverdict\torig_info\tox_info\n")
    for r in p2_rows:
        fh.write("\t".join(r) + "\n")
print("part2_sizes:", {v: sum(1 for r in p2_rows if r[1] == v) for v in set(r[1] for r in p2_rows)}, flush=True)

# ---------- Part 4: Disk-full ENOSPC (tmpfs) & RLIMIT_FSIZE (EFBIG) ----------
p4_rows = []

def err_class(rc, err_b):
    s = err_b.decode("utf-8", errors="replace").lower()
    if is_panic(rc, err_b):
        return "PANIC"
    if "full" in s or "(13)" in s:
        return "FULL"
    if "disk i/o error" in s or "(10)" in s or "ioerr" in s or "(266)" in s or "(522)" in s or "(778)" in s:
        return "IOERR"
    if rc == 0:
        return "OK"
    return f"ERR_{rc}"

def run_diskfull_case(tag, mode_sql, test_dir_o, test_dir_x, fsize_limit=None):
    setup_sql = (
        f"PRAGMA page_size=4096;\nPRAGMA journal_mode={mode_sql};\n"
        "CREATE TABLE t(id INTEGER PRIMARY KEY, p BLOB);\n"
        "WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM r WHERE n<=10)\n"
        "INSERT INTO t SELECT n, zeroblob(2000) FROM r;\n"
    )
    overflow_sql = (
        "BEGIN;\n"
        "WITH RECURSIVE r(n) AS (SELECT 100 UNION ALL SELECT n+1 FROM r WHERE n<=250)\n"
        "INSERT INTO t SELECT n, zeroblob(4000) FROM r;\n"
        "COMMIT;\n"
    )
    with tempfile.TemporaryDirectory(dir=work_dir) as base_td:
        bp = pathlib.Path(base_td)
        run_cli(orig_bin, bp, "test.db", setup_sql)
        # Run orig then ox sequentially so each gets the full constrained dir (matters on tiny tmpfs)
        for p in list(test_dir_o.iterdir()):
            if p.is_file():
                p.unlink()
        copy_db_set(bp, test_dir_o, "test.db")
        ro = run_cli(orig_bin, test_dir_o, "test.db", overflow_sql, timeout=60, fsize_limit=fsize_limit)
        rec_o = bp / "rec_o"
        rec_o.mkdir()
        copy_db_set(test_dir_o, rec_o, "test.db")
        for p in list(test_dir_o.iterdir()):
            if p.is_file():
                p.unlink()

        for p in list(test_dir_x.iterdir()):
            if p.is_file():
                p.unlink()
        copy_db_set(bp, test_dir_x, "test.db")
        rx = run_cli(ox_bin, test_dir_x, "test.db", overflow_sql, timeout=60, fsize_limit=fsize_limit)
        rec_x = bp / "rec_x"
        rec_x.mkdir()
        copy_db_set(test_dir_x, rec_x, "test.db")
        for p in list(test_dir_x.iterdir()):
            if p.is_file():
                p.unlink()

        co = err_class(ro[0], ro[2])
        cx = err_class(rx[0], rx[2])
        check = "PRAGMA integrity_check;\nSELECT count(*), sum(id) FROM t;\n"
        chk_o = run_cli(orig_bin, rec_o, "test.db", check, timeout=60)
        chk_x = run_cli(orig_bin, rec_x, "test.db", check, timeout=60)
        if cx == "PANIC":
            verdict = "PANIC"
        elif chk_x[0] != 0 or not chk_x[1].startswith(b"ok\n"):
            verdict = "CORRUPT"
        elif chk_o != chk_x:
            verdict = "RECOVERY_DIFF"
        elif co != cx:
            verdict = "ERR_CLASS_DIFF"
        else:
            verdict = "SAME"
        if verdict != "SAME":
            save_finding(
                f"p4_{tag}_{verdict}",
                f"tag={tag} verdict={verdict}\nORIG class={co} rc={ro[0]} err={ro[2][:400]!r}\n"
                f"OX class={cx} rc={rx[0]} err={rx[2][:400]!r}\n"
                f"REC_O={chk_o[1][:200]!r} REC_X={chk_x[1][:200]!r}\n",
            )
        p4_rows.append((tag, verdict, co, cx, chk_x[1].decode(errors="replace").strip().replace("\n", ";")))

if tinyfs_mounted:
    tfs = work_dir / "tinyfs"
    do = tfs / "o"
    dx = tfs / "x"
    do.mkdir(exist_ok=True)
    dx.mkdir(exist_ok=True)
    for jm in ("DELETE", "WAL"):
        run_diskfull_case(f"tmpfs_{jm}", jm, do, dx, fsize_limit=None)
    # VACUUM on tiny tmpfs (100 * 4KB = ~400KB > 512KB/2 so VACUUM temp copy hits ENOSPC)
    with tempfile.TemporaryDirectory(dir=work_dir) as bp_s:
        bp = pathlib.Path(bp_s)
        run_cli(orig_bin, bp, "test.db", "PRAGMA page_size=4096; CREATE TABLE t(id INT PRIMARY KEY, p BLOB); WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM r WHERE n<=80) INSERT INTO t SELECT n, zeroblob(4000) FROM r;")
        for p in list(do.iterdir()):
            if p.is_file():
                p.unlink()
        copy_db_set(bp, do, "test.db")
        ro = run_cli(orig_bin, do, "test.db", "VACUUM;", timeout=60)
        for p in list(do.iterdir()):
            if p.is_file():
                p.unlink()

        for p in list(dx.iterdir()):
            if p.is_file():
                p.unlink()
        copy_db_set(bp, dx, "test.db")
        rx = run_cli(ox_bin, dx, "test.db", "VACUUM;", timeout=60)
        rec_x = bp / "rec_x"
        rec_x.mkdir()
        copy_db_set(dx, rec_x, "test.db")
        for p in list(dx.iterdir()):
            if p.is_file():
                p.unlink()

        co, cx = err_class(ro[0], ro[2]), err_class(rx[0], rx[2])
        chk_x = run_cli(orig_bin, rec_x, "test.db", "PRAGMA integrity_check;\nSELECT count(*) FROM t;\n", timeout=60)
        verdict = "PANIC" if cx == "PANIC" else ("CORRUPT" if not chk_x[1].startswith(b"ok\n") else ("SAME" if co == cx else "ERR_CLASS_DIFF"))
        if verdict != "SAME":
            save_finding(f"p4_tmpfs_VACUUM_{verdict}", f"ORIG={co}({ro[2][:300]!r}) OX={cx}({rx[2][:300]!r}) chk={chk_x[1]!r}\n")
        p4_rows.append(("tmpfs_VACUUM", verdict, co, cx, chk_x[1].decode(errors="replace").strip().replace("\n", ";")))
    for d in (do, dx):
        for p in list(d.iterdir()):
            if p.is_file():
                p.unlink()
else:
    p4_rows.append(("tmpfs", "SKIP", "no_mount", "no_mount", "-"))

for jm in ("DELETE", "WAL"):
    for lim in (65536, 131072, 262144, 524288):
        with tempfile.TemporaryDirectory(dir=work_dir) as td:
            do = pathlib.Path(td) / "o"
            dx = pathlib.Path(td) / "x"
            do.mkdir()
            dx.mkdir()
            run_diskfull_case(f"fsize_{jm}_{lim}", jm, do, dx, fsize_limit=lim)

with (results_dir / "part4_diskfull.tsv").open("w", encoding="utf-8") as fh:
    fh.write("case\tverdict\torig_class\tox_class\trecovered\n")
    for r in p4_rows:
        fh.write("\t".join(r) + "\n")
print("part4_diskfull:", {v: sum(1 for r in p4_rows if r[1] == v) for v in set(r[1] for r in p4_rows)}, flush=True)

# ---------- Part 5: Hot-journal crash, WAL crash + 150 corrupted -wal mutants, mmap_size ----------
p5_rows = []
p5_counts = {}

def bump_p5(group, verdict):
    k = (group, verdict)
    p5_counts[k] = p5_counts.get(k, 0) + 1

def test_snapshot(group, label, db_bytes, aux_name, aux_bytes, probe_sql):
    def run_side(binary):
        with tempfile.TemporaryDirectory(dir=work_dir) as td:
            p = pathlib.Path(td)
            (p / "test.db").write_bytes(db_bytes)
            if aux_bytes is not None:
                (p / f"test.db-{aux_name}").write_bytes(aux_bytes)
            return run_cli(binary, p, "test.db", probe_sql, timeout=15)

    o1 = run_side(orig_bin)
    if o1[3]:
        bump_p5(group, "ORIG_TIMEOUT")
        return
    o2 = run_side(orig_bin)
    if o1 != o2:
        bump_p5(group, "FLAKY")
        return
    rx = run_side(ox_bin)
    if is_panic(rx[0], rx[2]):
        verdict = "PANIC"
    elif rx[3]:
        verdict = "HANG"
    elif rx != o1:
        verdict = "DIFF"
    else:
        verdict = "SAME"
    bump_p5(group, verdict)
    if verdict != "SAME":
        p5_rows.append((group, verdict, label, f"orig_rc={o1[0]} ox_rc={rx[0]}"))
        save_finding(
            f"p5_{group}_{label}_{verdict}",
            f"group={group} label={label} verdict={verdict}\n"
            f"ORIG rc={o1[0]} out={o1[1][:1000].decode(errors='replace')} err={o1[2][:1000].decode(errors='replace')}\n"
            f"OX rc={rx[0]} out={rx[1][:1000].decode(errors='replace')} err={rx[2][:1000].decode(errors='replace')}\n",
        )

# 5A: Hot-journal snapshots + corrupted/truncated journals
HOT_PROBE = "PRAGMA integrity_check;\nSELECT count(*), sum(id) FROM t;\n"
rng_j = random.Random(20261223)
for jm in ("DELETE", "TRUNCATE", "PERSIST"):
    with tempfile.TemporaryDirectory(dir=work_dir) as td:
        dbp = pathlib.Path(td) / "hot.db"
        jrnp = pathlib.Path(td) / "hot.db-journal"
        con = sqlite3.connect(str(dbp), isolation_level=None)
        try:
            con.execute("PRAGMA page_size=1024;")
            con.execute(f"PRAGMA journal_mode={jm};")
            con.execute("PRAGMA cache_size=5;")
            con.execute("CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT, b BLOB);")
            con.execute(
                "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<=80) "
                "INSERT INTO t SELECT n, printf('r%03d', n), zeroblob(600) FROM c;"
            )
            con.execute("BEGIN IMMEDIATE;")
            con.execute("UPDATE t SET v = v || '_dirty', b = zeroblob(700) WHERE id <= 60;")
            con.execute("DELETE FROM t WHERE id BETWEEN 61 AND 70;")
            con.execute("INSERT INTO t VALUES (200, 'new', zeroblob(900));")
            if not jrnp.is_file() or jrnp.stat().st_size < 512:
                bump_p5("hot_journal", "CAPTURE_ERR")
                p5_rows.append(("hot_journal", "CAPTURE_ERR", jm, f"sz={jrnp.stat().st_size if jrnp.is_file() else 0}"))
                con.execute("ROLLBACK;")
                continue
            db_b = dbp.read_bytes()
            jrn_b = jrnp.read_bytes()
            con.execute("ROLLBACK;")
        finally:
            con.close()
        test_snapshot("hot_journal", f"clean_{jm}", db_b, "journal", jrn_b, HOT_PROBE)
        if jm == "DELETE":
            for i in range(20):
                buf = bytearray(jrn_b)
                if i < 10:
                    cut = rng_j.randint(1, len(buf) - 1)
                    buf = buf[:cut]
                    tag = f"trunc_{i:02d}_{cut}"
                else:
                    for _ in range(rng_j.randint(1, 3)):
                        pos = rng_j.randrange(0, len(buf))
                        buf[pos] ^= rng_j.randint(1, 255)
                    tag = f"flip_{i:02d}"
                test_snapshot("hot_journal_corrupt", tag, db_b, "journal", bytes(buf), HOT_PROBE)

# 5B: WAL crash recovery + 150 corrupted -wal mutants
def wal_cksum(data, s0, s1, endian):
    fmt = endian + "II"
    for off in range(0, len(data) - 7, 8):
        x0, x1 = struct.unpack_from(fmt, data, off)
        s0 = (s0 + x0 + s1) & 0xffffffff
        s1 = (s1 + x1 + s0) & 0xffffffff
    return s0, s1

def recompute_wal_checksums(buf, page_size=4096):
    if len(buf) < 32:
        return
    magic = struct.unpack_from(">I", buf, 0)[0]
    if magic == 0x377f0682:
        endian = "<"
    elif magic == 0x377f0683:
        endian = ">"
    else:
        return
    s0, s1 = wal_cksum(buf[0:24], 0, 0, endian)
    struct.pack_into(">II", buf, 24, s0, s1)
    stride = 24 + page_size
    off = 32
    while off + stride <= len(buf):
        s0, s1 = wal_cksum(buf[off:off + 8], s0, s1, endian)
        s0, s1 = wal_cksum(buf[off + 24:off + stride], s0, s1, endian)
        struct.pack_into(">II", buf, off + 16, s0, s1)
        off += stride

WAL_PROBE = (
    "PRAGMA integrity_check;\n"
    "SELECT count(*), sum(id) FROM t;\n"
    "PRAGMA wal_checkpoint(TRUNCATE);\n"
    "PRAGMA integrity_check;\n"
)

with tempfile.TemporaryDirectory(dir=work_dir) as td:
    dbp = pathlib.Path(td) / "base.db"
    walp = pathlib.Path(td) / "base.db-wal"
    con = sqlite3.connect(str(dbp), isolation_level=None)
    try:
        con.execute("PRAGMA page_size=4096;")
        con.execute("PRAGMA journal_mode=WAL;")
        con.execute("PRAGMA wal_autocheckpoint=0;")
        con.execute("CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT, b BLOB);")
        con.execute("INSERT INTO t VALUES (1, 'init', zeroblob(200));")
        con.execute("PRAGMA wal_checkpoint(TRUNCATE);")
        # Write multiple committed transactions with autocheckpoint=0 while keeping con open
        con.execute("BEGIN;")
        con.execute(
            "WITH RECURSIVE c(n) AS (SELECT 2 UNION ALL SELECT n+1 FROM c WHERE n<=30) "
            "INSERT INTO t SELECT n, printf('wal_%03d', n), zeroblob(600) FROM c;"
        )
        con.execute("COMMIT;")
        con.execute("BEGIN;")
        con.execute("UPDATE t SET v = v || '_u' WHERE id % 3 = 0;")
        con.execute("DELETE FROM t WHERE id % 7 = 0;")
        con.execute("COMMIT;")
        assert walp.is_file(), "base.db-wal missing while WAL writer still open"
        wal_db_b = dbp.read_bytes()
        wal_b = walp.read_bytes()
    finally:
        con.close()
assert len(wal_b) >= 32 + 24 + 4096, f"base.db-wal too small: {len(wal_b)}"

test_snapshot("wal_crash", "clean_uncheckpointed", wal_db_b, "wal", wal_b, WAL_PROBE)
page_size = 4096
stride = 24 + page_size
n_frames = (len(wal_b) - 32) // stride
print(f"wal_base: db={len(wal_db_b)} wal={len(wal_b)} frames={n_frames}", flush=True)
rng_w = random.Random(20261222)
for i in range(150):
    buf = bytearray(wal_b)
    mode = i % 6
    if mode == 0:
        for _ in range(rng_w.randint(1, 3)):
            pos = rng_w.randrange(0, 32)
            buf[pos] ^= rng_w.randint(1, 255)
        tag = f"{i:03d}_wal_hdr"
    elif mode == 1:
        f = rng_w.randrange(n_frames)
        off = 32 + f * stride
        for _ in range(rng_w.randint(1, 3)):
            pos = off + rng_w.randrange(0, 24)
            buf[pos] ^= rng_w.randint(1, 255)
        tag = f"{i:03d}_wal_fhdr"
    elif mode == 2:
        f = rng_w.randrange(n_frames)
        off = 32 + f * stride
        for _ in range(rng_w.randint(1, 4)):
            pos = off + 24 + rng_w.randrange(0, page_size)
            buf[pos] = rng_w.randrange(0, 256)
        tag = f"{i:03d}_wal_payload"
    elif mode == 3:
        f = rng_w.randrange(n_frames)
        off = 32 + f * stride
        if rng_w.randrange(4) == 0:
            for _ in range(rng_w.randint(1, 2)):
                pos = off + rng_w.randrange(0, 8)
                buf[pos] ^= rng_w.randint(1, 255)
        else:
            for _ in range(rng_w.randint(1, 4)):
                pos = off + 24 + rng_w.randrange(0, page_size)
                buf[pos] = rng_w.randrange(0, 256)
        recompute_wal_checksums(buf, page_size)
        tag = f"{i:03d}_wal_rechk"
    elif mode == 4:
        cut = rng_w.randint(1, len(buf) - 1)
        buf = buf[:cut]
        tag = f"{i:03d}_wal_trunc{cut}"
    else:
        pos = rng_w.randrange(0, max(1, len(buf) - 64))
        ln = rng_w.randint(4, 64)
        fill = b"\x00" if rng_w.randrange(2) == 0 else b"\xff"
        buf[pos:pos + ln] = fill * ln
        tag = f"{i:03d}_wal_zero_ff"
    test_snapshot("wal_corrupt", tag, wal_db_b, "wal", bytes(buf), WAL_PROBE)

# 5C: PRAGMA mmap_size parity
for jm in ("DELETE", "WAL"):
    mmap_sql = (
        f"PRAGMA journal_mode={jm};\n"
        "PRAGMA mmap_size=67108864;\n"
        "PRAGMA mmap_size;\n"
        "CREATE TABLE m(id INTEGER PRIMARY KEY, v TEXT, b BLOB);\n"
        "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<=100)\n"
        "INSERT INTO m SELECT n, printf('m%04d', n), zeroblob(500) FROM c;\n"
        "SELECT count(*), sum(id), sum(length(b)) FROM m;\n"
        "PRAGMA integrity_check;\n"
    )
    with tempfile.TemporaryDirectory(dir=work_dir) as td:
        do = pathlib.Path(td) / "o"
        dx = pathlib.Path(td) / "x"
        do.mkdir()
        dx.mkdir()
        ro = run_cli(orig_bin, do, "m.db", mmap_sql, timeout=30)
        rx = run_cli(ox_bin, dx, "m.db", mmap_sql, timeout=30)
        if is_panic(rx[0], rx[2]):
            verdict = "PANIC"
        elif ro != rx:
            verdict = "DIFF"
        else:
            verdict = "SAME"
        bump_p5("mmap_size", verdict)
        if verdict != "SAME":
            p5_rows.append(("mmap_size", verdict, jm, f"orig_out={ro[1]!r} ox_out={rx[1]!r}"))
            save_finding(
                f"p5_mmap_{jm}_{verdict}",
                f"jm={jm} verdict={verdict}\nORIG rc={ro[0]} out={ro[1].decode(errors='replace')} err={ro[2].decode(errors='replace')}\n"
                f"OX rc={rx[0]} out={rx[1].decode(errors='replace')} err={rx[2].decode(errors='replace')}\n",
            )

with (results_dir / "part5_crash_wal_mmap.tsv").open("w", encoding="utf-8") as fh:
    fh.write("group\tverdict\tlabel\tinfo\n")
    for r in p5_rows:
        fh.write("\t".join(r) + "\n")

with (results_dir / "python_summary.txt").open("w", encoding="utf-8") as fh:
    fh.write("part2_sizes: " + str({v: sum(1 for r in p2_rows if r[1] == v) for v in sorted(set(r[1] for r in p2_rows))}) + "\n")
    fh.write("part4_diskfull: " + str({v: sum(1 for r in p4_rows if r[1] == v) for v in sorted(set(r[1] for r in p4_rows))}) + "\n")
    for g in ("hot_journal", "hot_journal_corrupt", "wal_crash", "wal_corrupt", "mmap_size"):
        parts = [f"{v}={p5_counts.get((g, v), 0)}" for v in ("SAME", "DIFF", "PANIC", "HANG", "FLAKY", "ORIG_TIMEOUT", "CAPTURE_ERR")]
        fh.write(f"part5_{g}: " + " ".join(parts) + "\n")
    fh.write(f"python_saved_findings={saved_findings} python_total_findings={len(all_findings)}\n")
print((results_dir / "python_summary.txt").read_text(), end="", flush=True)
PY

echo "=== Consolidated Check 5 summary ==="
{
  echo "=== scale_1g ==="
  cat "$RESULTS_DIR/scale_1g.tsv" 2>/dev/null || echo "missing"
  echo "=== scale_2g ==="
  cat "$RESULTS_DIR/scale_2g.tsv" 2>/dev/null || echo "missing"
  echo "=== scale_4g ==="
  cat "$RESULTS_DIR/scale_4g.tsv" 2>/dev/null || echo "missing"
  echo "=== oom_sweep ==="
  awk -F'\t' 'NR>1{c[$11]++} END{for(k in c) print k"="c[k]}' "$RESULTS_DIR/oom_sweep.tsv" 2>/dev/null | sort || echo "missing"
  echo "=== python_parts ==="
  cat "$RESULTS_DIR/python_summary.txt" 2>/dev/null || echo "missing"
  echo "=== saved_findings ==="
  ls -1 "$RESULTS_DIR/findings" 2>/dev/null | wc -l
} | tee "$RESULTS_DIR/summary.txt"
