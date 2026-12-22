#!/usr/bin/env bash
# Second variant hunt, API lens: one probe over rusqlite (original SQLite) and
# over ox-rusqlite. Each case runs in its own process and directory, twice on
# each engine. Writes to $RESULTS_DIR:
#   api.tsv   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
#   info.tsv  case, original on "unix", original on "unix-excl" (not judged)
# Names that begin with control_ are expected to be SAME.
#
# The original: rusqlite 0.44.0, the version whose API ox-rusqlite follows
# (its feature list is 0.44's, the hook setters return Result, SqlInputError
# exists without modern_sqlite; its libsqlite3-sys 0.41.0 bundles 3.55.0, the
# version that was translated). 0.37, which the first hunt used, differs in
# all of these. It is linked with this repository's original library, built
# from the same 3.55.0 with the options ox-sqlite was translated with.
#
# The VFS: that library is built with SQLITE_DEFAULT_UNIX_VFS="unix-excl", as
# the translation is. A program that moves from rusqlite to ox-rusqlite comes
# from rusqlite's bundled build, whose default is "unix", so the original
# opens its files with the VFS "unix" by name (QA_VFS), and ox-rusqlite uses
# its own default. It matters for the cases with a second process: C on
# "unix-excl" loses its lock too when the file is opened with ?mode=ro. What
# C does there is in info.tsv, to tell a flaw of that VFS from one of the
# translation. The other locking cases stay inside one process.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/api.tsv"
info="$RESULTS_DIR/info.tsv"
: >"$tsv"
: >"$info"

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"

cp -r "$here/probe" "$work/probe-orig"
cp -r "$here/probe" "$work/probe-ox"
echo 'rusqlite = { version = "=0.44.0", features = ["functions", "hooks"] }' >>"$work/probe-orig/Cargo.toml"
echo "rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [\"functions\", \"hooks\"] }" >>"$work/probe-ox/Cargo.toml"

SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
  RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" \
  CARGO_TARGET_DIR="$work/target-orig" \
  timeout -k 10 600 cargo build --release --manifest-path "$work/probe-orig/Cargo.toml"
CARGO_TARGET_DIR="$work/target-ox" \
  timeout -k 10 900 cargo build --release --manifest-path "$work/probe-ox/Cargo.toml"
orig="$work/target-orig/release/api-probe"
ox="$work/target-ox/release/api-probe"

run() { # ENGINE CASE TAG
  local dir="$work/run/$2-$3" out rc=0
  mkdir -p "$dir"
  case $1 in
    orig) out=$(QA_VFS=unix timeout -k 5 60 "$orig" "$2" "$dir" 2>"$dir.err") || rc=$? ;;
    excl) out=$(QA_VFS=unix-excl timeout -k 5 60 "$orig" "$2" "$dir" 2>"$dir.err") || rc=$? ;;
    ox) out=$(env -u QA_VFS timeout -k 5 60 "$ox" "$2" "$dir" 2>"$dir.err") || rc=$? ;;
  esac
  if [ "$rc" -ne 0 ]; then
    # (the panic's message: the line after "panicked at FILE")
    out="exit=$rc $out $(grep -m1 -A1 'panicked at' "$dir.err" | tail -n 1 || true)"
  fi
  # (a message may name the case's directory, which differs between runs)
  out=${out//"$dir"/DIR}
  printf '%s' "$out" | tr '\t\n' '  '
}

broken=0
report() { # CASE ORIG1 ORIG2 OX1 OX2
  local v o=$2 x=$4
  if [ "$2" != "$3" ] || [ "$4" != "$5" ]; then
    v=FLAKY
    [ "$2" = "$3" ] || o="$2 || $3"
    [ "$4" = "$5" ] || x="$4 || $5"
  elif [ "$2" = "$4" ]; then v=SAME
  else v=DIFF
  fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$1" "$o" "$x" | tee -a "$tsv"
  # the original must get through every case: otherwise the case is wrong
  case "$2$3" in *exit=*) echo "the original did not finish the case $1"; broken=1 ;; esac
}

for c in version \
  returning_waits_for_reader control_returning_no_reader \
  returning_busy_timeout_reader_stays control_plain_insert_busy_timeout_reader_stays \
  autocommit_write_waits_for_reader_runs_once explicit_transaction_waits_for_reader_runs_once \
  control_autocommit_write_no_reader \
  writer_not_starved_by_new_reader control_writer_waits_for_one_reader \
  second_process_write_after_uri_ro_read second_process_write_after_attach_uri_ro_read \
  control_second_process_write_uri_ro_not_read control_second_process_write_open_flag_read_only \
  control_second_process_write_one_connection \
  interrupt_between_steps interrupt_before_first_step \
  control_steps_without_interrupt control_interrupt_long_query_from_thread \
  execute_foreign_key_check_no_rows execute_select_no_rows \
  control_execute_select_with_row control_execute_update_no_match \
  commit_hook_panics control_commit_hook_false control_commit_hook_true \
  progress_handler_panics control_progress_handler_false control_progress_handler_true \
  error_code_of_sql_input_error control_text_of_sql_input_error control_error_code_of_constraint; do
  report "$c" "$(run orig "$c" o1)" "$(run orig "$c" o2)" "$(run ox "$c" x1)" "$(run ox "$c" x2)"
done

for c in returning_waits_for_reader returning_busy_timeout_reader_stays \
  autocommit_write_waits_for_reader_runs_once writer_not_starved_by_new_reader \
  second_process_write_after_uri_ro_read second_process_write_after_attach_uri_ro_read \
  control_second_process_write_uri_ro_not_read control_second_process_write_open_flag_read_only \
  control_second_process_write_one_connection; do
  printf '%s\t%s\t%s\n' "$c" "$(run orig "$c" i1)" "$(run excl "$c" i2)" >>"$info"
done
echo "--- info (the original on unix and on unix-excl, not judged)"
cat "$info"
exit $broken
