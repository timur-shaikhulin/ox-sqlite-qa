#!/usr/bin/env bash
# Check 4 (Rust-specific):
#   Part A: build ox-sqlite with overflow-checks=on and debug-assertions=on in a
#           scratch target directory and run every scenario in corpus/ and
#           candidates/ against ORIG_SQLITE3.
#   Part B: compare localtime/utc date functions across 6 timezones (glibc vs jiff).
# Exit 0 when the check itself completed (findings go into RESULTS_DIR).
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
S="$root/.agents/skills/ox-sqlite-qa/scripts"
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR/checked_logs"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

echo "=== Part A: checked-overflow + debug-assertions build ==="
oxsrc=$("$root/ci/fetch_ox_src.sh") || { echo "failed to fetch ox-sqlite source" >&2; exit 2; }
ox_crate=$(realpath "$oxsrc/ox-sqlite") || { echo "missing ox-sqlite crate" >&2; exit 2; }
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

echo "=== Part B: multi-TZ localtime/utc parity ==="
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
for tz in UTC America/New_York Europe/Berlin Asia/Tokyo Australia/Lord_Howe Pacific/Chatham; do
  safe_tz=${tz//\//_}
  TZ="$tz" "$ORIG_SQLITE3" -batch :memory: <"$work/tz.sql" >"$work/orig.$safe_tz.out" 2>"$work/orig.$safe_tz.err"
  orc=$?
  TZ="$tz" "$OX_SQLITE3" -batch :memory: <"$work/tz.sql" >"$work/ox.$safe_tz.out" 2>"$work/ox.$safe_tz.err"
  xrc=$?
  {
    printf 'rc=%s\n' "$orc"
    cat "$work/orig.$safe_tz.out"
    printf '---stderr---\n'
    cat "$work/orig.$safe_tz.err"
  } >"$work/orig.$safe_tz.all"
  {
    printf 'rc=%s\n' "$xrc"
    cat "$work/ox.$safe_tz.out"
    printf '---stderr---\n'
    cat "$work/ox.$safe_tz.err"
  } >"$work/ox.$safe_tz.all"
  if cmp -s "$work/orig.$safe_tz.all" "$work/ox.$safe_tz.all"; then
    printf 'SAME\t%s\n' "$tz" >>"$tz_tsv"
    tz_same=$((tz_same + 1))
    echo "tz: SAME $tz"
  else
    diff -u --label "orig/$tz" --label "ox/$tz" "$work/orig.$safe_tz.all" "$work/ox.$safe_tz.all" >"$RESULTS_DIR/tz_${safe_tz}.diff"
    printf 'DIFF\t%s\n' "$tz" >>"$tz_tsv"
    tz_diff=$((tz_diff + 1))
    echo "tz: DIFF $tz"
  fi
done

{
  echo "checked: same=$c_same diff=$c_diff panic=$c_panic flaky=$c_flaky error=$c_err"
  echo "tz: same=$tz_same diff=$tz_diff"
} | tee "$RESULTS_DIR/summary.txt"
exit 0
