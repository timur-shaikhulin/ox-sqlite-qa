#!/usr/bin/env bash
# Check 4 (Rust-specific):
#   Part A: build ox-sqlite with overflow-checks=on and debug-assertions=on in a
#           scratch target directory and run every scenario in corpus/ and
#           candidates/ against ORIG_SQLITE3.
#   Part B: compare localtime/utc date functions across 13 TZ formats (glibc vs jiff).
#   Part C: deep limits, stack depth, wide tables, huge blobs, and hard_heap_limit
#           (release + checked-overflow builds vs ORIG_SQLITE3).
#   Part D: filesystem, symlinks, permissions, URIs, VFS, missing TMPDIR, load_extension.
#   Part E: ox-rusqlite public Rust API & concurrency probe.
# Exit 0 when the check itself completed (findings go into RESULTS_DIR).
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
S="$root/.agents/skills/ox-sqlite-qa/scripts"
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR/checked_logs" "$RESULTS_DIR/limits_logs" "$RESULTS_DIR/fs_logs"
work=$(mktemp -d)
cleanup() {
  chmod -R u+rwX "$work" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

echo "=== Part A: checked-overflow + debug-assertions build ==="
oxsrc=$("$root/ci/fetch_ox_src.sh") || { echo "failed to fetch ox-sqlite source" >&2; exit 2; }
ox_crate=$(realpath "$oxsrc/ox-sqlite") || { echo "missing ox-sqlite crate" >&2; exit 2; }
ox_rusqlite_crate=$(realpath "$oxsrc/ox-rusqlite") || { echo "missing ox-rusqlite crate" >&2; exit 2; }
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

checked_tsv="$RESULTS_DIR/checked.tsv"
: >"$checked_tsv"
c_same=0; c_diff=0; c_panic=0; c_flaky=0; c_err=0
while IFS= read -r -d '' sql; do
  rel=${sql#"$root/"}
  log_name=$(echo "$rel" | tr '/' '_').log
  log_path="$RESULTS_DIR/checked_logs/$log_name"
  OX_SQLITE3="$work/ox-checked" PERF_RATIO=20 "$S/diff_run.sh" "$sql" >"$log_path" 2>&1
  rc=$?
  case $rc in
    0)
      st=SAME; c_same=$((c_same + 1)); rm -f "$log_path" ;;
    1)
      if grep -qE "panicked at|overflow|SIGABRT|exit 101" "$log_path"; then
        st=PANIC; c_panic=$((c_panic + 1))
      else
        st=DIFF; c_diff=$((c_diff + 1))
      fi ;;
    3)
      st=FLAKY; c_flaky=$((c_flaky + 1)) ;;
    *)
      st=ERROR; c_err=$((c_err + 1)) ;;
  esac
  printf '%s\t%s\n' "$st" "$rel" >>"$checked_tsv"
  echo "checked: $st $rel"
done < <(find "$root/corpus" "$root/candidates" -type f -name '*.sql' -print0 2>/dev/null | sort -z)

echo "=== Part B: multi-TZ localtime/utc parity (13 TZ formats) ==="
cat >"$work/tz.sql" <<'EOSQL'
SELECT '1900-01-01', datetime('1900-01-01 12:00:00', 'localtime'), strftime('%Y-%m-%d %H:%M:%S %Z', '1900-01-01 12:00:00', 'localtime');
SELECT '1945-06-01', datetime('1945-06-01 12:00:00', 'localtime'), datetime('1945-06-01 12:00:00', 'utc');
SELECT '1969-12-31', datetime('1969-12-31 23:59:59', 'localtime'), datetime('1969-12-31 23:59:59', 'utc');
SELECT '1970-01-01', datetime('1970-01-01 00:00:00', 'localtime'), unixepoch('1970-01-01 00:00:00', 'utc');
SELECT '1986-04-27', datetime('1986-04-27 01:30:00', 'localtime'), datetime('1986-04-27 06:30:00', 'localtime'), datetime('1986-04-27 07:30:00', 'localtime');
SELECT '2007-03-11', datetime('2007-03-11 06:30:00', 'localtime'), datetime('2007-03-11 07:30:00', 'localtime');
SELECT 'us-sf-1', datetime('2024-03-10 01:30:00', 'utc'), datetime('2024-03-10 01:30:00', 'localtime');
SELECT 'us-sf-2', datetime('2024-03-10 02:30:00', 'utc'), datetime('2024-03-10 02:30:00', 'localtime');
SELECT 'us-sf-3', datetime('2024-03-10 03:30:00', 'utc'), datetime('2024-03-10 03:30:00', 'localtime');
SELECT 'us-sf-u', datetime('2024-03-10 06:59:59', 'localtime'), datetime('2024-03-10 07:00:00', 'localtime'), datetime('2024-03-10 07:01:00', 'localtime');
SELECT 'eu-sf-1', datetime('2024-03-31 00:30:00', 'localtime'), datetime('2024-03-31 01:00:00', 'localtime'), datetime('2024-03-31 01:30:00', 'localtime');
SELECT 'eu-sf-2', datetime('2024-03-31 02:30:00', 'utc'), datetime('2024-03-31 03:30:00', 'utc');
SELECT 'eu-fb-1', datetime('2024-10-27 00:30:00', 'localtime'), datetime('2024-10-27 01:00:00', 'localtime'), datetime('2024-10-27 01:30:00', 'localtime');
SELECT 'eu-fb-2', datetime('2024-10-27 02:00:00', 'localtime'), datetime('2024-10-27 02:30:00', 'utc'), datetime('2024-10-27 03:30:00', 'utc');
SELECT 'us-fb-1', datetime('2024-11-03 00:30:00', 'utc'), datetime('2024-11-03 01:30:00', 'utc'), datetime('2024-11-03 02:30:00', 'utc');
SELECT 'us-fb-2', datetime('2024-11-03 05:30:00', 'localtime'), datetime('2024-11-03 06:30:00', 'localtime'), datetime('2024-11-03 07:30:00', 'localtime');
SELECT 'y2038-a', datetime('2038-01-19 03:14:07', 'localtime'), unixepoch('2038-01-19 03:14:07', 'utc');
SELECT 'y2038-b', datetime('2038-01-19 03:14:08', 'localtime'), unixepoch('2038-01-19 03:14:08', 'utc');
SELECT '2050-07-01', datetime('2050-07-01 12:00:00', 'localtime'), datetime('2050-07-01 12:00:00', 'utc');
SELECT '2099-12-31', datetime('2099-12-31 23:59:59', 'localtime'), datetime('2099-12-31 23:59:59', 'utc');
SELECT 'lh-dst', datetime('2024-04-06 15:30:00', 'localtime'), datetime('2024-10-05 15:30:00', 'localtime');
SELECT 'ch-dst', datetime('2024-04-06 14:00:00', 'localtime'), datetime('2024-09-28 14:00:00', 'localtime');
SELECT 'fmt-tz', strftime('%Y-%m-%d %H:%M:%S', '2024-01-15 12:00:00', 'localtime'), strftime('%Y-%m-%d %H:%M:%S', '2024-07-15 12:00:00', 'localtime');
SELECT 'epoch-lt', datetime(0, 'unixepoch', 'localtime'), datetime(1704067200, 'unixepoch', 'localtime'), datetime(1719792000, 'unixepoch', 'localtime');
EOSQL

tz_tsv="$RESULTS_DIR/tz.tsv"
: >"$tz_tsv"
tz_same=0; tz_diff=0
tz_cases=(
  "UTC"
  "America/New_York"
  "Europe/Berlin"
  "Asia/Tokyo"
  "Australia/Lord_Howe"
  "Pacific/Chatham"
  ":America/New_York"
  "EST5EDT,M3.2.0,M11.1.0"
  "CET-1CEST,M3.5.0,M10.5.0/3"
  "IST-5:30"
  "UTC+0"
  ""
  "NoSuchZone/Invalid"
)
for tz in "${tz_cases[@]}"; do
  label=${tz:-EMPTY}
  safe_tz=$(printf '%s' "$label" | tr '/:,+ ' '_____')
  TZ="$tz" "$ORIG_SQLITE3" -batch :memory: <"$work/tz.sql" >"$work/orig.$safe_tz.out" 2>"$work/orig.$safe_tz.err"
  orc=$?
  TZ="$tz" "$OX_SQLITE3" -batch :memory: <"$work/tz.sql" >"$work/ox.$safe_tz.out" 2>"$work/ox.$safe_tz.err"
  xrc=$?
  {
    printf 'rc=%s\n' "$orc"
    cat "$work/orig.$safe_tz.out"
    printf '%s\n' '---stderr---'
    cat "$work/orig.$safe_tz.err"
  } >"$work/orig.$safe_tz.all"
  {
    printf 'rc=%s\n' "$xrc"
    cat "$work/ox.$safe_tz.out"
    printf '%s\n' '---stderr---'
    cat "$work/ox.$safe_tz.err"
  } >"$work/ox.$safe_tz.all"
  if cmp -s "$work/orig.$safe_tz.all" "$work/ox.$safe_tz.all"; then
    printf 'SAME\t%s\n' "$label" >>"$tz_tsv"
    tz_same=$((tz_same + 1))
    echo "tz: SAME $label"
  else
    diff -u --label "orig/$label" --label "ox/$label" "$work/orig.$safe_tz.all" "$work/ox.$safe_tz.all" >"$RESULTS_DIR/tz_${safe_tz}.diff"
    printf 'DIFF\t%s\n' "$label" >>"$tz_tsv"
    tz_diff=$((tz_diff + 1))
    echo "tz: DIFF $label"
  fi
done

echo "=== Part C: deep limits, stack depth, wide tables, huge blobs, hard_heap_limit ==="
mkdir -p "$work/limits"
python3 - "$work/limits" <<'PY'
import pathlib, sys
d = pathlib.Path(sys.argv[1])
def write(name, s):
    (d / name).write_text(s + "\n", encoding="utf-8")

def nest_expr(depth):
    return "SELECT " + ("(" * depth) + "1" + (")" * depth) + ";"

write("expr_depth_500.sql", nest_expr(500))
write("expr_depth_999.sql", nest_expr(999))
write("expr_depth_1005.sql", nest_expr(1005))

write("compound_499.sql", "SELECT count(*) FROM (" + " UNION ALL ".join(f"SELECT {i}" for i in range(499)) + ");")
write("compound_505.sql", "SELECT count(*) FROM (" + " UNION ALL ".join(f"SELECT {i}" for i in range(505)) + ");")

def trig_sql(limit):
    return f"""PRAGMA recursive_triggers = ON;
CREATE TABLE tc(n INTEGER);
INSERT INTO tc VALUES (0);
CREATE TRIGGER tr AFTER UPDATE ON tc WHEN NEW.n < {limit} BEGIN UPDATE tc SET n = NEW.n + 1; END;
UPDATE tc SET n = 1;
SELECT n FROM tc;"""

write("trigger_depth_500.sql", trig_sql(500))
write("trigger_depth_1005.sql", trig_sql(1005))

def wide_sql(n, tbl):
    cols = ", ".join(f"c{i} INT" for i in range(n))
    vals = ", ".join(str(i % 97) for i in range(n))
    return f"""CREATE TABLE {tbl}({cols});
INSERT INTO {tbl} VALUES ({vals});
SELECT c0, c{n//2}, c{n-1} FROM {tbl};
VACUUM;
PRAGMA integrity_check;"""

write("wide_2000_cols.sql", wide_sql(2000, "w"))
write("wide_2001_cols.sql", wide_sql(2001, "w2"))

write("big_blob_50mb.sql", """SELECT length(zeroblob(50000000)), length(hex(zeroblob(5000000)));
CREATE TABLE b(x BLOB);
INSERT INTO b VALUES (zeroblob(10000000));
SELECT length(x) FROM b;
PRAGMA integrity_check;""")

in_vals = ",".join(str(i) for i in range(1, 10001))
write("in_list_10000.sql", f"SELECT 9999 IN ({in_vals}), 10001 IN ({in_vals});")

write("hard_heap_limit.sql", """PRAGMA hard_heap_limit = 2097152;
SELECT length(zeroblob(10000000));
WITH RECURSIVE r(n, s) AS (SELECT 1, printf('%01000d', 1) UNION ALL SELECT n + 1, s || printf('%01000d', n) FROM r WHERE n < 5000) SELECT count(*) FROM r;
SELECT 42;""")
PY

run_case() { # LABEL BINARY SQL_FILE OUT_DIR
  local label=$1 bin=$2 sql=$3 odir=$4 t0 t1
  mkdir -p "$odir/db"
  t0=$(date +%s%N)
  ( cd "$odir/db" && timeout 120 "$bin" -batch test.db <"$sql" >"$odir/out" 2>"$odir/err" )
  echo $? >"$odir/rc"
  t1=$(date +%s%N)
  echo $(( (t1 - t0) / 1000000 )) >"$odir/ms"
  ( cd "$odir/db" && find . -type f -print0 | sort -z | xargs -0 -r sha256sum ) >"$odir/files"
}

cmp_dirs() { # A B -> 0 if same
  local same=0 f
  for f in rc out err files; do
    if ! cmp -s "$1/$f" "$2/$f"; then
      same=1
      echo "=== $f differs ==="
      diff -u --label "orig/$f" --label "ox/$f" "$1/$f" "$2/$f" | head -n 40
    fi
  done
  return $same
}

limits_tsv="$RESULTS_DIR/limits.tsv"
: >"$limits_tsv"
l_same=0; l_diff=0; l_panic=0; l_slow=0
for sql in "$work/limits/"*.sql; do
  name=$(basename "$sql")
  for mode in release checked; do
    bin=$OX_SQLITE3
    [ "$mode" = checked ] && bin=$work/ox-checked
    od="$work/lim_${name}_${mode}_orig"
    xd="$work/lim_${name}_${mode}_ox"
    run_case orig "$ORIG_SQLITE3" "$sql" "$od"
    run_case ox "$bin" "$sql" "$xd"
    oms=$(cat "$od/ms"); xms=$(cat "$xd/ms")
    log="$RESULTS_DIR/limits_logs/${name}_${mode}.log"
    if cmp_dirs "$od" "$xd" >"$log"; then
      rm -f "$log"
      note=""
      if [ "$mode" = release ] && [ "$oms" -ge 50 ] && [ "$xms" -gt $(( oms * 3 )) ]; then
        note="SLOW"
        l_slow=$((l_slow + 1))
      fi
      printf 'SAME\t%s\t%s\t%sms/%sms\t%s\n' "$mode" "$name" "$oms" "$xms" "$note" >>"$limits_tsv"
      l_same=$((l_same + 1))
      echo "limits[$mode]: SAME $name (${oms}ms/${xms}ms) $note"
    else
      if grep -qE "panicked at|overflow|SIGABRT|stack overflow|rc=101|rc=134|rc=139" "$log" "$xd/err" "$xd/rc" 2>/dev/null; then
        st=PANIC; l_panic=$((l_panic + 1))
      else
        st=DIFF; l_diff=$((l_diff + 1))
      fi
      printf '%s\t%s\t%s\t%sms/%sms\n' "$st" "$mode" "$name" "$oms" "$xms" >>"$limits_tsv"
      echo "limits[$mode]: $st $name (${oms}ms/${xms}ms)"
    fi
  done
done

echo "=== Part D: filesystem, symlinks, permissions, URIs, VFS, env, load_extension ==="
fs_tsv="$RESULTS_DIR/fs.tsv"
: >"$fs_tsv"
f_same=0; f_diff=0

cmp_dirs_no_files() { # A B -> 0 if same
  local same=0 f
  for f in rc out err; do
    if ! cmp -s "$1/$f" "$2/$f"; then
      same=1
      echo "=== $f differs ==="
      diff -u --label "orig/$f" --label "ox/$f" "$1/$f" "$2/$f" | head -n 40
    fi
  done
  return $same
}

run_fs_case() { # NAME SETUP_FN_BODY
  local name=$1 body=$2
  local od="$work/fs_${name}_orig" xd="$work/fs_${name}_ox"
  mkdir -p "$od/d" "$xd/d"
  (
    cd "$od/d" || exit 2
    BIN="$ORIG_SQLITE3" DIR="$od/d" eval "$body" >"$od/out" 2>"$od/err"
    echo $? >"$od/rc"
  )
  (
    cd "$xd/d" || exit 2
    BIN="$OX_SQLITE3" DIR="$xd/d" eval "$body" >"$xd/out" 2>"$xd/err"
    echo $? >"$xd/rc"
  )
  chmod -R u+rwX "$od/d" "$xd/d" 2>/dev/null || true
  sed -i "s#$od/d#DIR#g" "$od/out" "$od/err"
  sed -i "s#$xd/d#DIR#g" "$xd/out" "$xd/err"
  local log="$RESULTS_DIR/fs_logs/${name}.log"
  if cmp_dirs_no_files "$od" "$xd" >"$log"; then
    rm -f "$log"
    printf 'SAME\t%s\n' "$name" >>"$fs_tsv"
    f_same=$((f_same + 1))
    echo "fs: SAME $name"
  else
    printf 'DIFF\t%s\n' "$name" >>"$fs_tsv"
    f_diff=$((f_diff + 1))
    echo "fs: DIFF $name"
  fi
}

run_fs_case "symlink_rw" '
  "$BIN" -batch real.db "CREATE TABLE t(x INT); INSERT INTO t VALUES (1);"
  ln -s real.db link.db
  "$BIN" -batch link.db "PRAGMA journal_mode=WAL; INSERT INTO t VALUES (2); SAVEPOINT s; INSERT INTO t VALUES (3); ROLLBACK TO s; RELEASE s; PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode=DELETE;"
  "$BIN" -batch link.db "SELECT x FROM t ORDER BY x; PRAGMA integrity_check;"
  "$BIN" -batch real.db "SELECT x FROM t ORDER BY x; PRAGMA integrity_check;"
'

run_fs_case "symlink_dangling" '
  ln -s target.db dangle.db
  "$BIN" -batch dangle.db "CREATE TABLE t(x INT); INSERT INTO t VALUES (7);"
  test -f target.db && echo "target_exists=1" || echo "target_exists=0"
  "$BIN" -batch target.db "SELECT x FROM t; PRAGMA integrity_check;"
'

run_fs_case "readonly_file" '
  "$BIN" -batch test.db "CREATE TABLE t(x INT); INSERT INTO t VALUES (1);"
  chmod 444 test.db
  "$BIN" -batch test.db "SELECT x FROM t;"
  "$BIN" -batch test.db "INSERT INTO t VALUES (2);"
  irc=$?
  chmod 644 test.db
  echo "insert_rc=$irc"
'

run_fs_case "readonly_dir" '
  mkdir -p sub
  "$BIN" -batch sub/test.db "CREATE TABLE t(x INT); INSERT INTO t VALUES (1);"
  chmod 555 sub
  "$BIN" -batch sub/test.db "SELECT x FROM t;"
  "$BIN" -batch sub/test.db "INSERT INTO t VALUES (2);"
  irc=$?
  chmod 755 sub
  echo "insert_rc=$irc"
'

run_fs_case "uri_modes" '
  "$BIN" -batch test.db "CREATE TABLE t(x INT); INSERT INTO t VALUES (10);"
  "$BIN" -batch "file:test.db?mode=ro" "SELECT x FROM t;"
  "$BIN" -batch "file:test.db?mode=ro" "INSERT INTO t VALUES (11);"
  echo "ro_rc=$?"
  "$BIN" -batch "file:test.db?immutable=1" "SELECT x FROM t;"
  "$BIN" -batch "file:test.db?immutable=1" "INSERT INTO t VALUES (12);"
  echo "imm_rc=$?"
  "$BIN" -batch "file:none.db?vfs=unix-none" "CREATE TABLE u(a); INSERT INTO u VALUES (1); SELECT a FROM u;"
  echo "none_rc=$?"
  "$BIN" -batch "file:dot.db?vfs=unix-dotfile" "CREATE TABLE u(a); INSERT INTO u VALUES (2); SELECT a FROM u;"
  echo "dot_rc=$?"
  "$BIN" -batch "file:excl.db?vfs=unix-excl" "CREATE TABLE u(a); INSERT INTO u VALUES (3); SELECT a FROM u;"
  echo "excl_rc=$?"
'

run_fs_case "special_paths" '
  mkdir -p "dir space" sub
  "$BIN" -batch "dir space/café_#1.db" "CREATE TABLE t(x INT); INSERT INTO t VALUES (1); SELECT x FROM t;"
  "$BIN" -batch "./sub/../rel.db" "CREATE TABLE t(x INT); INSERT INTO t VALUES (2); SELECT x FROM t;"
  "$BIN" -batch "sub//dup.db" "CREATE TABLE t(x INT); INSERT INTO t VALUES (3); SELECT x FROM t;"
  "$BIN" -batch "rel.db" "SELECT x FROM t;"
  "$BIN" -batch "sub/dup.db" "SELECT x FROM t;"
'

run_fs_case "missing_tmpdir" '
  SQLITE_TMPDIR=/nonexistent_qa_tmpdir TMPDIR=/nonexistent_qa_tmpdir "$BIN" -batch test.db "PRAGMA temp_store=FILE; PRAGMA cache_size=-16; CREATE TEMP TABLE tt(a INT, b TEXT); WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<200) INSERT INTO tt SELECT n, printf('\''%050d'\'', n) FROM c; SELECT count(*) FROM tt ORDER BY b;"
  echo "tmp_rc=$?"
'

run_fs_case "load_extension_missing" '
  "$BIN" -batch :memory: "SELECT load_extension('\''nonexistent_qa_ext_xyz'\'');"
  echo "ext_rc=$?"
'

echo "=== Part E: ox-rusqlite public Rust API & concurrency probe ==="
probe_dir="$work/rusqlite-probe"
mkdir -p "$probe_dir/src"
cat >"$probe_dir/Cargo.toml" <<EOF
[package]
name = "rusqlite-probe"
version = "0.1.0"
edition = "2024"

[workspace]

[dependencies]
ox-rusqlite = { path = "$ox_rusqlite_crate", features = ["bundled-full", "session", "preupdate_hook", "cache"] }
EOF

cat >"$probe_dir/src/main.rs" <<'RS'
use ox_rusqlite as rusqlite;
use rusqlite::backup::{Backup, StepResult};
use rusqlite::blob::ZeroBlob;
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, Error, ErrorCode, OpenFlags};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn orig_integrity(path: &Path) -> std::result::Result<String, String> {
    let orig = std::env::var("ORIG_SQLITE3").map_err(|e| e.to_string())?;
    let ps = path.to_string_lossy();
    let out = Command::new(orig)
        .args(["-batch", ps.as_ref(), "PRAGMA integrity_check;"])
        .output()
        .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if !out.status.success() {
        return Err(format!("rc={:?} stdout={stdout:?} stderr={stderr:?}", out.status.code()));
    }
    Ok(stdout)
}

fn check_rw_alias(base: &Path, p1: &Path, p2: &Path) -> std::result::Result<(), String> {
    let c1 = Connection::open(p1).map_err(|e| format!("open p1: {e}"))?;
    c1.busy_timeout(Duration::from_millis(500)).ok();
    let c2 = Connection::open(p2).map_err(|e| format!("open p2: {e}"))?;
    c2.busy_timeout(Duration::from_millis(500)).ok();
    c1.execute_batch("CREATE TABLE IF NOT EXISTS t(x INT); INSERT INTO t VALUES (42);")
        .map_err(|e| format!("write c1: {e}"))?;
    let n: i64 = c2
        .query_row("SELECT count(*) FROM t", [], |r| r.get(0))
        .map_err(|e| format!("read c2: {e}"))?;
    if n < 1 {
        return Err(format!("expected >=1 row, got {n}"));
    }
    drop(c1);
    drop(c2);
    let _ = base;
    Ok(())
}

fn run_probe(name: &str, f: impl FnOnce() -> std::result::Result<(), String>) -> bool {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(())) => {
            println!("PASS {name}");
            true
        }
        Ok(Err(msg)) => {
            println!("FAIL {name}: {msg}");
            false
        }
        Err(p) => {
            let msg = p
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "non-string panic".to_string());
            println!("PANIC {name}: {msg}");
            false
        }
    }
}

fn main() {
    let tmp = PathBuf::from(std::env::var("PROBE_DIR").expect("PROBE_DIR"));
    let orig_cwd = std::env::current_dir().expect("cwd");
    let mut pass = 0usize;
    let mut fail = 0usize;
    let mut record = |ok: bool| {
        if ok {
            pass += 1;
        } else {
            fail += 1;
        }
    };

    record(run_probe("path_alias_dot_slash", || {
        let d = tmp.join("p1");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        std::env::set_current_dir(&d).map_err(|e| e.to_string())?;
        let r = check_rw_alias(&d, Path::new("a.db"), Path::new("./a.db"));
        let _ = std::env::set_current_dir(&orig_cwd);
        r
    }));

    record(run_probe("path_alias_abs", || {
        let d = tmp.join("p2");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        std::env::set_current_dir(&d).map_err(|e| e.to_string())?;
        let abs = d.join("a.db");
        let r = check_rw_alias(&d, Path::new("a.db"), &abs);
        let _ = std::env::set_current_dir(&orig_cwd);
        r
    }));

    record(run_probe("path_alias_symlink", || {
        let d = tmp.join("p3");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let real = d.join("a.db");
        let link = d.join("link.db");
        Connection::open(&real)
            .and_then(|c| c.execute_batch("CREATE TABLE t(x INT);"))
            .map_err(|e| e.to_string())?;
        symlink(&real, &link).map_err(|e| e.to_string())?;
        check_rw_alias(&d, &real, &link)
    }));

    record(run_probe("path_alias_uri", || {
        let d = tmp.join("p4");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let real = d.join("a.db");
        Connection::open(&real)
            .and_then(|c| c.execute_batch("CREATE TABLE t(x INT);"))
            .map_err(|e| e.to_string())?;
        let uri = format!("file:{}?mode=rwc", real.display());
        let c1 = Connection::open(&real).map_err(|e| format!("open real: {e}"))?;
        let c2 = Connection::open_with_flags(
            &uri,
            OpenFlags::SQLITE_OPEN_URI
                | OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE,
        )
        .map_err(|e| format!("open uri: {e}"))?;
        c1.execute("INSERT INTO t VALUES (99)", [])
            .map_err(|e| format!("insert c1: {e}"))?;
        let n: i64 = c2
            .query_row("SELECT count(*) FROM t", [], |r| r.get(0))
            .map_err(|e| format!("read c2: {e}"))?;
        if n != 1 {
            return Err(format!("expected 1, got {n}"));
        }
        Ok(())
    }));

    record(run_probe("path_alias_uncreated_rel", || {
        let d = tmp.join("p5");
        std::fs::create_dir_all(d.join("sub")).map_err(|e| e.to_string())?;
        std::env::set_current_dir(&d).map_err(|e| e.to_string())?;
        let r = check_rw_alias(&d, Path::new("sub/../new.db"), Path::new("new.db"));
        let _ = std::env::set_current_dir(&orig_cwd);
        r
    }));

    record(run_probe("open_nofollow_symlink", || {
        let d = tmp.join("p6");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let real = d.join("real.db");
        let link = d.join("link.db");
        Connection::open(&real)
            .and_then(|c| c.execute_batch("CREATE TABLE t(x INT);"))
            .map_err(|e| e.to_string())?;
        symlink(&real, &link).map_err(|e| e.to_string())?;
        match Connection::open_with_flags(
            &link,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        ) {
            Ok(_) => Err("NOFOLLOW unexpectedly opened symlink".to_string()),
            Err(_) => Ok(()),
        }
    }));

    record(run_probe("readonly_file_fallback", || {
        let d = tmp.join("p7");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let p = d.join("ro.db");
        {
            let c = Connection::open(&p).map_err(|e| e.to_string())?;
            c.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (5);")
                .map_err(|e| e.to_string())?;
        }
        let mut perms = std::fs::metadata(&p).map_err(|e| e.to_string())?.permissions();
        perms.set_mode(0o444);
        std::fs::set_permissions(&p, perms).map_err(|e| e.to_string())?;
        let res = (|| {
            let c = Connection::open(&p).map_err(|e| format!("open ro: {e}"))?;
            let x: i64 = c
                .query_row("SELECT x FROM t", [], |r| r.get(0))
                .map_err(|e| format!("select ro: {e}"))?;
            if x != 5 {
                return Err(format!("expected 5, got {x}"));
            }
            match c.execute("INSERT INTO t VALUES (6)", []) {
                Ok(_) => Err("insert on 0444 file unexpectedly succeeded".to_string()),
                Err(Error::SqliteFailure(fe, _)) if fe.code == ErrorCode::ReadOnly => Ok(()),
                Err(e) => Err(format!("expected ReadOnly, got {e:?}")),
            }
        })();
        if let Ok(m) = std::fs::metadata(&p) {
            let mut rp = m.permissions();
            rp.set_mode(0o644);
            let _ = std::fs::set_permissions(&p, rp);
        }
        res
    }));

    record(run_probe("multithread_wal_stress", || {
        let d = tmp.join("p8");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let p = d.join("wal.db");
        let c = Connection::open(&p).map_err(|e| e.to_string())?;
        c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE hit(tid INT, seq INT);")
            .map_err(|e| e.to_string())?;
        let errs = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for tid in 0..8 {
                let p = &p;
                let errs = &errs;
                s.spawn(move || {
                    let conn = match Connection::open(p) {
                        Ok(c) => c,
                        Err(e) => {
                            eprintln!("thread {tid} open err: {e}");
                            errs.fetch_add(1, Ordering::Relaxed);
                            return;
                        }
                    };
                    let _ = conn.busy_timeout(Duration::from_secs(5));
                    for seq in 0..40 {
                        if let Err(e) = conn.execute("INSERT INTO hit VALUES (?1, ?2)", [tid, seq]) {
                            eprintln!("thread {tid} seq {seq} err: {e}");
                            errs.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                });
            }
        });
        let e = errs.load(Ordering::Relaxed);
        let n: i64 = c
            .query_row("SELECT count(*) FROM hit", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        drop(c);
        let ic = orig_integrity(&p)?;
        if e != 0 || n != 320 || ic != "ok" {
            return Err(format!("errs={e} rows={n} orig_integrity={ic:?}"));
        }
        Ok(())
    }));

    record(run_probe("udf_panic_isolation", || {
        let d = tmp.join("p9");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let p = d.join("boom.db");
        let other = d.join("other.db");
        let c = Connection::open(&p).map_err(|e| e.to_string())?;
        c.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (1);")
            .map_err(|e| e.to_string())?;
        c.create_scalar_function("boom", 0, FunctionFlags::SQLITE_UTF8, |_| -> rusqlite::Result<i64> {
            panic!("udf boom")
        })
        .map_err(|e| e.to_string())?;
        let call_res = catch_unwind(AssertUnwindSafe(|| {
            c.query_row("SELECT boom()", [], |r| r.get::<_, i64>(0))
        }));
        let mem_ok = Connection::open_in_memory()
            .and_then(|mc| mc.query_row("SELECT 1", [], |r| r.get::<_, i64>(0)))
            .map_err(|e| format!("memory db broken after panic: {e}"))?;
        let other_ok = Connection::open(&other)
            .and_then(|oc| {
                oc.execute_batch("CREATE TABLE o(a INT); INSERT INTO o VALUES (7);")?;
                oc.query_row("SELECT a FROM o", [], |r| r.get::<_, i64>(0))
            })
            .map_err(|e| format!("other db broken after panic: {e}"))?;
        let call_desc = match &call_res {
            Ok(Ok(v)) => format!("Ok({v})"),
            Ok(Err(e)) => format!("Err({e})"),
            Err(_) => "Panicked".to_string(),
        };
        drop(c);
        let reopen_res = Connection::open(&p)
            .and_then(|rc| rc.query_row("SELECT x FROM t", [], |r| r.get::<_, i64>(0)));
        let ic = orig_integrity(&p)?;
        if mem_ok != 1 || other_ok != 7 || ic != "ok" {
            return Err(format!("call={call_desc} mem={mem_ok} other={other_ok} ic={ic:?} reopen={reopen_res:?}"));
        }
        if let Err(e) = reopen_res {
            return Err(format!("call={call_desc} same-file reopen failed after UDF panic: {e}"));
        }
        Ok(())
    }));

    record(run_probe("prepare_cached_schema_change", || {
        let c = Connection::open_in_memory().map_err(|e| e.to_string())?;
        c.execute_batch("CREATE TABLE t(a INT); INSERT INTO t VALUES (1);")
            .map_err(|e| e.to_string())?;
        {
            let mut st = c.prepare_cached("SELECT * FROM t").map_err(|e| e.to_string())?;
            let cols = st.column_count();
            let v: i64 = st.query_row([], |r| r.get(0)).map_err(|e| e.to_string())?;
            if cols != 1 || v != 1 {
                return Err(format!("before alter: cols={cols} v={v}"));
            }
        }
        c.execute_batch("ALTER TABLE t ADD COLUMN b INT DEFAULT 7;")
            .map_err(|e| e.to_string())?;
        let mut st = c.prepare_cached("SELECT * FROM t").map_err(|e| e.to_string())?;
        let cols_before_step = st.column_count();
        let (a, b): (i64, i64) = st
            .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?;
        let mut st2 = c.prepare_cached("SELECT * FROM t").map_err(|e| e.to_string())?;
        let cols_after_step = st2.column_count();
        if cols_before_step != 2 || cols_after_step != 2 || a != 1 || b != 7 {
            return Err(format!("after alter: cols_before_step={cols_before_step} cols_after_step={cols_after_step} a={a} b={b}"));
        }
        Ok(())
    }));

    record(run_probe("serialize_deserialize_corrupt", || {
        let mut c = Connection::open_in_memory().map_err(|e| e.to_string())?;
        c.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (123);")
            .map_err(|e| e.to_string())?;
        let bytes = c.serialize("main").map_err(|e| e.to_string())?.to_vec();
        let mut ro = Connection::open_in_memory().map_err(|e| e.to_string())?;
        ro.deserialize_read_exact("main", &bytes[..], bytes.len(), true)
            .map_err(|e| format!("deserialize ro: {e}"))?;
        let v: i64 = ro
            .query_row("SELECT x FROM t", [], |r| r.get(0))
            .map_err(|e| format!("select ro: {e}"))?;
        if v != 123 {
            return Err(format!("expected 123, got {v}"));
        }
        match ro.execute("INSERT INTO t VALUES (456)", []) {
            Ok(_) => return Err("write to read-only deserialized db succeeded".to_string()),
            Err(Error::SqliteFailure(fe, _)) if fe.code == ErrorCode::ReadOnly => {}
            Err(e) => return Err(format!("expected ReadOnly, got {e:?}")),
        }
        let garbage = vec![0xDEu8; 4096];
        let mut bad = Connection::open_in_memory().map_err(|e| e.to_string())?;
        let d_res = bad.deserialize_read_exact("main", &garbage[..], garbage.len(), true);
        if d_res.is_ok() {
            match bad.query_row("SELECT * FROM sqlite_schema", [], |r| r.get::<_, String>(0)) {
                Ok(_) => return Err("corrupt garbage db query unexpectedly succeeded".to_string()),
                Err(_) => {}
            }
        }
        Ok(())
    }));

    record(run_probe("backup_while_mutating", || {
        let src = Connection::open_in_memory().map_err(|e| e.to_string())?;
        src.execute_batch("PRAGMA page_size=512; CREATE TABLE t(x INT, p BLOB);")
            .map_err(|e| e.to_string())?;
        for i in 0..40i64 {
            src.execute("INSERT INTO t VALUES (?1, zeroblob(400))", [i])
                .map_err(|e| e.to_string())?;
        }
        let mut dst = Connection::open_in_memory().map_err(|e| e.to_string())?;
        {
            let bk = Backup::new(&src, &mut dst).map_err(|e| e.to_string())?;
            let r1 = bk.step(1).map_err(|e| format!("step 1: {e}"))?;
            if r1 == StepResult::More {
                src.execute("INSERT INTO t VALUES (999, zeroblob(400))", [])
                    .map_err(|e| format!("mutate src: {e}"))?;
            }
            bk.run_to_completion(5, Duration::from_millis(1), None)
                .map_err(|e| format!("finish: {e}"))?;
        }
        let sn: i64 = src.query_row("SELECT count(*) FROM t", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        let dn: i64 = dst.query_row("SELECT count(*) FROM t", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        if sn != dn {
            return Err(format!("src count {sn} != dst count {dn}"));
        }
        Ok(())
    }));

    record(run_probe("backup_file_same_conn", || {
        let d = tmp.join("p_bk_same");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let src_p = d.join("src1.db");
        let dst_p = d.join("dst1.db");
        let src = Connection::open(&src_p).map_err(|e| e.to_string())?;
        src.execute_batch("PRAGMA page_size=512; CREATE TABLE t(x INT, p BLOB);")
            .map_err(|e| e.to_string())?;
        for i in 0..40i64 {
            src.execute("INSERT INTO t VALUES (?1, zeroblob(400))", [i])
                .map_err(|e| e.to_string())?;
        }
        let mut dst = Connection::open(&dst_p).map_err(|e| e.to_string())?;
        {
            let bk = Backup::new(&src, &mut dst).map_err(|e| e.to_string())?;
            let r1 = bk.step(1).map_err(|e| format!("step 1: {e}"))?;
            if r1 == StepResult::More {
                src.execute("INSERT INTO t VALUES (999, zeroblob(400))", [])
                    .map_err(|e| format!("mutate src: {e}"))?;
            }
            bk.run_to_completion(5, Duration::from_millis(1), None)
                .map_err(|e| format!("finish: {e}"))?;
        }
        let sn: i64 = src.query_row("SELECT count(*) FROM t", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        let dn: i64 = dst.query_row("SELECT count(*) FROM t", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        if sn != dn {
            return Err(format!("src count {sn} != dst count {dn}"));
        }
        Ok(())
    }));

    record(run_probe("backup_file_other_conn", || {
        let d = tmp.join("p_bk_other");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let src_p = d.join("src2.db");
        let dst_p = d.join("dst2.db");
        let src = Connection::open(&src_p).map_err(|e| e.to_string())?;
        src.busy_timeout(Duration::from_secs(2)).ok();
        src.execute_batch("PRAGMA journal_mode=WAL; PRAGMA page_size=512; CREATE TABLE t(x INT, p BLOB);")
            .map_err(|e| e.to_string())?;
        for i in 0..40i64 {
            src.execute("INSERT INTO t VALUES (?1, zeroblob(400))", [i])
                .map_err(|e| e.to_string())?;
        }
        let src2 = Connection::open(&src_p).map_err(|e| format!("open src2: {e}"))?;
        src2.busy_timeout(Duration::from_secs(2)).ok();
        let mut dst = Connection::open(&dst_p).map_err(|e| e.to_string())?;
        {
            let bk = Backup::new(&src, &mut dst).map_err(|e| e.to_string())?;
            let r1 = bk.step(1).map_err(|e| format!("step 1: {e}"))?;
            if r1 == StepResult::More {
                src2.execute("INSERT INTO t VALUES (999, zeroblob(400))", [])
                    .map_err(|e| format!("mutate src2: {e}"))?;
            }
            bk.run_to_completion(5, Duration::from_millis(1), None)
                .map_err(|e| format!("finish: {e}"))?;
        }
        let sn: i64 = src.query_row("SELECT count(*) FROM t", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        let dn: i64 = dst.query_row("SELECT count(*) FROM t", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        if sn != dn {
            return Err(format!("src count {sn} != dst count {dn}"));
        }
        Ok(())
    }));

    record(run_probe("blob_io_bounds", || {
        let c = Connection::open_in_memory().map_err(|e| e.to_string())?;
        c.execute_batch("CREATE TABLE b(d BLOB);").map_err(|e| e.to_string())?;
        c.execute("INSERT INTO b VALUES (?1)", [ZeroBlob(16)]).map_err(|e| e.to_string())?;
        let rowid = c.last_insert_rowid();
        let mut blob = c.blob_open("main", "b", "d", rowid, false).map_err(|e| e.to_string())?;
        blob.write_all(b"0123456789abcdef").map_err(|e| e.to_string())?;
        blob.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        let mut buf = [0u8; 16];
        blob.read_exact(&mut buf).map_err(|e| e.to_string())?;
        if &buf != b"0123456789abcdef" {
            return Err(format!("blob mismatch: {buf:?}"));
        }
        blob.seek(SeekFrom::Start(16)).map_err(|e| e.to_string())?;
        match blob.write(b"x") {
            Ok(0) | Err(_) => Ok(()),
            Ok(n) => Err(format!("write past end wrote {n} bytes")),
        }
    }));

    println!("PROBE_SUMMARY pass={pass} fail={fail}");
}
RS

probe_out="$RESULTS_DIR/rusqlite_probe.txt"
CARGO_TARGET_DIR="$work/rusqlite-target" \
  cargo build --release --manifest-path "$probe_dir/Cargo.toml" \
  >"$probe_out.build" 2>&1
pbuild_rc=$?
if [ $pbuild_rc -ne 0 ]; then
  echo "rusqlite-probe build FAILED (rc=$pbuild_rc)"
  tail -n 60 "$probe_out.build" | tee "$probe_out"
  exit 2
fi
mkdir -p "$work/probe_tmp"
ORIG_SQLITE3="$ORIG_SQLITE3" PROBE_DIR="$work/probe_tmp" \
  "$work/rusqlite-target/release/rusqlite-probe" >"$probe_out" 2>&1
cat "$probe_out"
p_pass=$(grep -c '^PASS ' "$probe_out" || true)
p_fail=$(grep -cE '^(FAIL|PANIC) ' "$probe_out" || true)

echo "=== Part F: refutation & threshold verification ==="
# F1: trigger depth sweep + ASan/UBSan check + nesting variants
sweep_tsv="$RESULTS_DIR/trigger_sweep.tsv"
printf 'depth\torig_rc\torig_out\tox_rc\tox_out\tox_err\n' >"$sweep_tsv"
for d in 10 25 50 100 150 200 250 300 350 400 450 500; do
  tsql="$work/trig_$d.sql"
  cat >"$tsql" <<EOSQL
PRAGMA recursive_triggers = ON;
CREATE TABLE tc(n INTEGER);
INSERT INTO tc VALUES (0);
CREATE TRIGGER tr AFTER UPDATE ON tc WHEN NEW.n < $d BEGIN UPDATE tc SET n = NEW.n + 1; END;
UPDATE tc SET n = 1;
SELECT n FROM tc;
EOSQL
  mkdir -p "$work/sw_o_$d" "$work/sw_x_$d"
  ( cd "$work/sw_o_$d" && "$ORIG_SQLITE3" -batch t.db <"$tsql" >out 2>err; echo $? >rc )
  ( cd "$work/sw_x_$d" && "$OX_SQLITE3" -batch t.db <"$tsql" >out 2>err; echo $? >rc )
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' \
    "$d" \
    "$(cat "$work/sw_o_$d/rc")" "$(tr '\n' ' ' <"$work/sw_o_$d/out" | xargs)" \
    "$(cat "$work/sw_x_$d/rc")" "$(tr '\n' ' ' <"$work/sw_x_$d/out" | xargs)" \
    "$(tr '\n' ' ' <"$work/sw_x_$d/err" | xargs)" >>"$sweep_tsv"
done
cat "$sweep_tsv"

{
  echo "=== ORIG_SQLITE3_SAN trigger_depth_oom.sql ==="
  ASAN_OPTIONS=detect_leaks=1 UBSAN_OPTIONS=print_stacktrace=1:halt_on_error=1 \
    "$ORIG_SQLITE3_SAN" -batch "$work/san_trig.db" <"$root/candidates/trigger_depth_oom.sql"
  echo "san_rc=$?"
} >"$RESULTS_DIR/trigger_san.txt" 2>&1
cat "$RESULTS_DIR/trigger_san.txt"

python3 - "$work" <<'PY'
import pathlib, sys
w = pathlib.Path(sys.argv[1])
sp = ["BEGIN;"]
for i in range(1000):
    sp.append(f"SAVEPOINT s{i};")
sp.append("CREATE TABLE sp_t(x INT); INSERT INTO sp_t VALUES (1);")
sp.append("RELEASE s0;")
sp.append("COMMIT;")
sp.append("SELECT x FROM sp_t;")
(w / "savepoint_depth_1000.sql").write_text("\n".join(sp) + "\n", encoding="utf-8")

vw = ["CREATE TABLE vbase(x INT); INSERT INTO vbase VALUES (7);", "CREATE VIEW v0 AS SELECT x FROM vbase;"]
for i in range(1, 50):
    vw.append(f"CREATE VIEW v{i} AS SELECT x FROM v{i-1};")
vw.append("SELECT x FROM v49;")
(w / "view_depth_50.sql").write_text("\n".join(vw) + "\n", encoding="utf-8")
PY

{
  for vname in savepoint_depth_1000.sql view_depth_50.sql; do
    echo "=== $vname ==="
    mkdir -p "$work/nv_o_$vname" "$work/nv_x_$vname"
    ( cd "$work/nv_o_$vname" && timeout 60 "$ORIG_SQLITE3" -batch t.db <"$work/$vname" >out 2>err; echo $? >rc )
    ( cd "$work/nv_x_$vname" && timeout 60 "$OX_SQLITE3" -batch t.db <"$work/$vname" >out 2>err; echo $? >rc )
    echo "orig rc=$(cat "$work/nv_o_$vname/rc") out=$(tr '\n' ' ' <"$work/nv_o_$vname/out") err=$(tr '\n' ' ' <"$work/nv_o_$vname/err")"
    echo "ox   rc=$(cat "$work/nv_x_$vname/rc") out=$(tr '\n' ' ' <"$work/nv_x_$vname/out") err=$(tr '\n' ' ' <"$work/nv_x_$vname/err")"
  done
} >"$RESULTS_DIR/nesting_variants.txt" 2>&1
cat "$RESULTS_DIR/nesting_variants.txt"

# F2: Direct C SQLite 3.55.0 check for backup mutation and prepare_v2 column_count
cat >"$work/c_refute.c" <<'CEOF'
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "sqlite3.h"

static int query_int(sqlite3 *db, const char *sql, int *out) {
  sqlite3_stmt *st = NULL;
  int rc = sqlite3_prepare_v2(db, sql, -1, &st, NULL);
  if (rc != SQLITE_OK) return rc;
  rc = sqlite3_step(st);
  if (rc == SQLITE_ROW) *out = sqlite3_column_int(st, 0);
  sqlite3_finalize(st);
  return rc == SQLITE_ROW ? SQLITE_OK : rc;
}

static void populate(sqlite3 *db, int wal) {
  char *err = NULL;
  if (wal) sqlite3_exec(db, "PRAGMA journal_mode=WAL;", NULL, NULL, &err);
  sqlite3_exec(db, "PRAGMA page_size=512; CREATE TABLE t(x INT, p BLOB);", NULL, NULL, &err);
  for (int i = 0; i < 40; i++) {
    char buf[128];
    snprintf(buf, sizeof(buf), "INSERT INTO t VALUES (%d, zeroblob(400));", i);
    sqlite3_exec(db, buf, NULL, NULL, &err);
  }
}

static void test_backup(const char *label, const char *src_path, const char *dst_path, int wal, int other_conn) {
  sqlite3 *src = NULL, *src2 = NULL, *dst = NULL;
  int rc = sqlite3_open(src_path, &src);
  if (rc != SQLITE_OK) { printf("%s: open src rc=%d\n", label, rc); return; }
  sqlite3_busy_timeout(src, 2000);
  populate(src, wal);
  if (other_conn) {
    rc = sqlite3_open(src_path, &src2);
    if (rc != SQLITE_OK) { printf("%s: open src2 rc=%d\n", label, rc); sqlite3_close(src); return; }
    sqlite3_busy_timeout(src2, 2000);
  }
  rc = sqlite3_open(dst_path, &dst);
  if (rc != SQLITE_OK) { printf("%s: open dst rc=%d\n", label, rc); if (src2) sqlite3_close(src2); sqlite3_close(src); return; }
  sqlite3_backup *bk = sqlite3_backup_init(dst, "main", src, "main");
  if (!bk) { printf("%s: backup_init failed: %s\n", label, sqlite3_errmsg(dst)); goto done; }
  int s1 = sqlite3_backup_step(bk, 1);
  int mut_rc = -999;
  if (s1 == SQLITE_OK) {
    sqlite3 *mut = other_conn ? src2 : src;
    mut_rc = sqlite3_exec(mut, "INSERT INTO t VALUES (999, zeroblob(400));", NULL, NULL, NULL);
  }
  int s2 = sqlite3_backup_step(bk, -1);
  int fin = sqlite3_backup_finish(bk);
  int sn = -1, dn = -1;
  query_int(src, "SELECT count(*) FROM t;", &sn);
  query_int(dst, "SELECT count(*) FROM t;", &dn);
  printf("%s: s1=%d mut_rc=%d s2=%d fin=%d src=%d dst=%d\n", label, s1, mut_rc, s2, fin, sn, dn);
done:
  if (dst) sqlite3_close(dst);
  if (src2) sqlite3_close(src2);
  if (src) sqlite3_close(src);
}

static void test_prepare_alter(void) {
  sqlite3 *db = NULL;
  sqlite3_open(":memory:", &db);
  sqlite3_exec(db, "CREATE TABLE t(a INT); INSERT INTO t VALUES (1);", NULL, NULL, NULL);
  sqlite3_stmt *st = NULL;
  sqlite3_prepare_v2(db, "SELECT * FROM t", -1, &st, NULL);
  int c0 = sqlite3_column_count(st);
  sqlite3_step(st);
  sqlite3_reset(st);
  sqlite3_exec(db, "ALTER TABLE t ADD COLUMN b INT DEFAULT 7;", NULL, NULL, NULL);
  int c_before_step = sqlite3_column_count(st);
  int rc_step = sqlite3_step(st);
  int c_after_step = sqlite3_column_count(st);
  int v0 = sqlite3_column_int(st, 0);
  int v1 = sqlite3_column_int(st, 1);
  printf("c_prepare_alter_colcount: c0=%d c_before_step=%d rc_step=%d c_after_step=%d v0=%d v1=%d\n",
         c0, c_before_step, rc_step, c_after_step, v0, v1);
  sqlite3_finalize(st);
  sqlite3_close(db);
}

int main(int argc, char **argv) {
  const char *d = argc > 1 ? argv[1] : ".";
  char s1[256], d1[256], s2[256], d2[256];
  snprintf(s1, sizeof(s1), "%s/src1.db", d);
  snprintf(d1, sizeof(d1), "%s/dst1.db", d);
  snprintf(s2, sizeof(s2), "%s/src2.db", d);
  snprintf(d2, sizeof(d2), "%s/dst2.db", d);
  test_backup("c_backup_mem_mutating", ":memory:", ":memory:", 0, 0);
  test_backup("c_backup_file_same_conn", s1, d1, 0, 0);
  test_backup("c_backup_file_other_conn", s2, d2, 1, 1);
  test_prepare_alter();
  return 0;
}
CEOF

mkdir -p "$work/c_refute_dir"
{
  gcc -O2 -I"$root/build/src/amalgamation" "$work/c_refute.c" "$root/build/orig/libsqlite3_orig.a" -lpthread -ldl -lm -o "$work/c_refute" &&
  "$work/c_refute" "$work/c_refute_dir"
} >"$RESULTS_DIR/c_refute.txt" 2>&1
cat "$RESULTS_DIR/c_refute.txt"

{
  echo "checked: same=$c_same diff=$c_diff panic=$c_panic flaky=$c_flaky error=$c_err"
  echo "tz: same=$tz_same diff=$tz_diff"
  echo "limits: same=$l_same diff=$l_diff panic=$l_panic slow=$l_slow"
  echo "fs: same=$f_same diff=$f_diff"
  echo "rusqlite_probe: pass=$p_pass fail=$p_fail"
} | tee "$RESULTS_DIR/summary.txt"
exit 0
