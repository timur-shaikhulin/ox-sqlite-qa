#!/usr/bin/env bash
# Variant hunt, OS lens: the same probe over rusqlite (original SQLite) and
# over ox-rusqlite. Each case runs in its own process and directory.
# Writes $RESULTS_DIR/os.tsv: verdict, case, original value, ox value.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}" "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
orig_sh=$(realpath "$ORIG_SQLITE3")
ox_sh=$(realpath "$OX_SQLITE3")
work=$(mktemp -d)
trap 'chmod -R u+rwX "$work" 2>/dev/null || true; rm -rf "$work"' EXIT
: >"$RESULTS_DIR/os.tsv"

report() { # CASE ORIG1 ORIG2 OX
  local v o=$2
  if [ "$2" != "$3" ]; then v=FLAKY; o="$2 || $3"
  elif [ "$2" = "$4" ]; then v=SAME
  else v=DIFF
  fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$1" "$o" "$4" | tee -a "$RESULTS_DIR/os.tsv"
}

# Through SQLite's own API (the two shells): a WAL database read without
# write access. First: it needs no cargo build. The original creates the
# database for both engines.
sql='SELECT count(*), sum(x) FROM t;'
shell_case() { # BIN CASE TAG
  local dir="$work/sh/$2-$3" out rc=0
  mkdir -p "$dir"
  timeout -k 5 60 "$orig_sh" "$dir/x.db" "PRAGMA journal_mode=WAL; CREATE TABLE t(x); INSERT INTO t VALUES(1),(2);" >/dev/null 2>&1 || rc=$?
  if [ "$rc" -ne 0 ]; then printf 'setup rc=%s' "$rc"; return; fi
  case $2 in
    shell_wal_readonly_flag) out=$(cd "$dir" && timeout -k 5 60 "$1" -readonly x.db "$sql" 2>&1) || rc=$? ;;
    shell_wal_uri_mode_ro) out=$(cd "$dir" && timeout -k 5 60 "$1" 'file:x.db?mode=ro' "$sql" 2>&1) || rc=$? ;;
    control_original_on_unix_excl) # does SQLite fail the same way on the VFS ox-sqlite uses?
      local uri='file:x.db?mode=ro'
      [ "$1" = "$orig_sh" ] && uri='file:x.db?mode=ro&vfs=unix-excl'
      out=$(cd "$dir" && timeout -k 5 60 "$1" "$uri" "$sql" 2>&1) || rc=$? ;;
    shell_wal_mode_444) chmod 444 "$dir/x.db"; out=$(cd "$dir" && timeout -k 5 60 "$1" x.db "$sql" 2>&1) || rc=$? ;;
  esac
  out=${out//"$dir"/DIR}
  printf 'rc=%s %s' "$rc" "$out" | tr '\t\n' '  '
}
for c in shell_wal_readonly_flag shell_wal_uri_mode_ro shell_wal_mode_444 control_original_on_unix_excl; do
  report "$c" "$(shell_case "$orig_sh" "$c" o1)" "$(shell_case "$orig_sh" "$c" o2)" "$(shell_case "$ox_sh" "$c" x)"
done

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"

cp -r "$here/probe" "$work/probe-orig"
cp -r "$here/probe" "$work/probe-ox"
echo 'rusqlite = { version = "=0.37.0", features = ["backup", "blob"] }' >>"$work/probe-orig/Cargo.toml"
echo "rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [\"backup\", \"blob\"] }" >>"$work/probe-ox/Cargo.toml"

SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
  RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" \
  CARGO_TARGET_DIR="$work/target-orig" \
  timeout -k 10 1200 cargo build --release --manifest-path "$work/probe-orig/Cargo.toml"
CARGO_TARGET_DIR="$work/target-ox" \
  timeout -k 10 1800 cargo build --release --manifest-path "$work/probe-ox/Cargo.toml"
orig="$work/target-orig/release/os-probe"
ox="$work/target-ox/release/os-probe"

run() { # BIN CASE TAG
  local dir="$work/run/$2-$3" out rc=0
  mkdir -p "$dir"
  out=$(timeout -k 5 60 "$1" "$2" "$dir" 2>"$dir.err") || rc=$?
  if [ "$rc" -ne 0 ]; then
    out="exit=$rc $(grep -m1 -A1 'panicked at' "$dir.err" | tr '\t\n' '  ' || true)"
  fi
  # (a message may name the case's directory, which differs between runs)
  out=${out//"$dir"/DIR}
  printf '%s' "$out" | tr '\t\n' '  '
}

for c in version \
  busy_timeout_default busy_api_timeout_contended busy_pragma_timeout_contended \
  busy_api_after_pragma_contended busy_wal_checkpoint_waits_for_reader busy_blob_open_waits \
  busy_backup_destination_locked busy_backup_source_locked \
  backup_source_in_write_transaction backup_of_wal_database_journal_mode \
  ro_query_only_value ro_create_temp_table ro_attach_memory_and_write ro_vacuum_into \
  ro_journal_mode_wal ro_backup_into_read_only ro_hot_journal \
  attach_file_open_in_another_connection open_file_attached_by_another_connection \
  shared_memdb_vfs shared_cache_by_open_flag shared_cache_uri_parameter_order \
  path_of_non_utf8_name journal_and_wal_mode_of_a_0600_database \
  ro_wal_open_flag ro_wal_uri_mode_ro wal_database_without_write_permission \
  second_process_while_open second_process_after_uri_read_only_connection; do
  report "$c" "$(run "$orig" "$c" o1)" "$(run "$orig" "$c" o2)" "$(run "$ox" "$c" x)"
done
exit 0
