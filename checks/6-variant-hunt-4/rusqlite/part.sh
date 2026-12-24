#!/usr/bin/env bash
# Fourth variant hunt, ox-rusqlite against rusqlite 0.44.0: one probe over
# rusqlite (original SQLite) and over ox-rusqlite. Each case runs in its own
# process and directory, twice on each engine. Writes to $RESULTS_DIR:
#   rusqlite.tsv  SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
#   info.tsv      time case, original on "unix", on "unix-excl" (not judged)
# Names that begin with control_ are expected to be SAME.
#
# The original is linked with this repository's library, built from the same
# 3.55.0 with the options ox-sqlite was translated with. That library's
# default VFS is "unix-excl"; a program that moves from rusqlite comes from
# "unix", so the original opens its files with "unix" by name (QA_VFS).
#
# time_ cases print us=N, the best of three runs in the process; the least of
# three processes counts. DIFF: ox-sqlite takes more than three times as long
# as the original (and at least 20 ms more).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/rusqlite.tsv"
info="$RESULTS_DIR/info.tsv"
: >"$tsv"
: >"$info"

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"

features='["functions", "hooks", "trace", "backup", "collation", "vtab"]'
cp -r "$here/probe" "$work/probe-orig"
cp -r "$here/probe" "$work/probe-ox"
echo "rusqlite = { version = \"=0.44.0\", features = $features }" >>"$work/probe-orig/Cargo.toml"
echo "rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = $features }" >>"$work/probe-ox/Cargo.toml"

SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
  RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" \
  CARGO_TARGET_DIR="$work/target-orig" \
  timeout -k 10 600 cargo build --release --manifest-path "$work/probe-orig/Cargo.toml"
CARGO_TARGET_DIR="$work/target-ox" \
  timeout -k 10 900 cargo build --release --features ox --manifest-path "$work/probe-ox/Cargo.toml"
orig="$work/target-orig/release/rusqlite-probe"
ox="$work/target-ox/release/rusqlite-probe"

run() { # ENGINE CASE TAG
  local dir="$work/run/$2-$3" out rc=0 limit=20
  case $2 in threads_*|time_*) limit=60 ;; esac
  mkdir -p "$dir"
  case $1 in
    orig) out=$(QA_VFS=unix timeout -k 5 $limit "$orig" "$2" "$dir" 2>"$dir.err") || rc=$? ;;
    excl) out=$(QA_VFS=unix-excl timeout -k 5 $limit "$orig" "$2" "$dir" 2>"$dir.err") || rc=$? ;;
    ox) out=$(env -u QA_VFS timeout -k 5 $limit "$ox" "$2" "$dir" 2>"$dir.err") || rc=$? ;;
  esac
  if [ "$rc" -ne 0 ]; then
    # (the panic's message: the line after "panicked at FILE")
    out="exit=$rc $out $(grep -m1 -A1 'panicked at' "$dir.err" | tail -n 1 || true)"
  fi
  # (a message may name the case's directory, which differs between runs)
  out=${out//"$dir"/DIR}
  rm -rf "$dir"
  printf '%s' "$out" | tr '\t\n' '  '
}

broken=0
line() { # VERDICT CASE ORIGINAL OX
  printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4" | tee -a "$tsv"
  # the original must get through every case: otherwise the case is wrong
  case "$3" in *exit=*) echo "the original did not finish the case $2"; broken=1 ;; esac
}

report() { # CASE ORIG1 ORIG2 OX1 OX2
  local v o=$2 x=$4
  if [ "$2" != "$3" ] || [ "$4" != "$5" ]; then
    v=FLAKY
    [ "$2" = "$3" ] || o="$2 || $3"
    [ "$4" = "$5" ] || x="$4 || $5"
  elif [ "$2" = "$4" ]; then v=SAME
  else v=DIFF
  fi
  line "$v" "$1" "$o" "$x"
}

least() { # OUTPUT... : the least us=N, or the first output that is not one
  local s m=
  for s in "$@"; do
    [[ $s =~ ^us=([0-9]+)$ ]] || { printf '%s' "$s"; return; }
    if [ -z "$m" ] || [ "${BASH_REMATCH[1]}" -lt "$m" ]; then m=${BASH_REMATCH[1]}; fi
  done
  printf '%s' "$m"
}

timed() { # CASE
  local o x v=SAME
  # (in turns, so that a slow moment of the machine meets both)
  local o1 o2 o3 x1 x2 x3
  o1=$(run orig "$1" o1); x1=$(run ox "$1" x1)
  o2=$(run orig "$1" o2); x2=$(run ox "$1" x2)
  o3=$(run orig "$1" o3); x3=$(run ox "$1" x3)
  o=$(least "$o1" "$o2" "$o3")
  x=$(least "$x1" "$x2" "$x3")
  if [[ $o =~ ^[0-9]+$ && $x =~ ^[0-9]+$ ]]; then
    if [ "$x" -gt $((o * 3)) ] && [ "$x" -gt $((o + 20000)) ]; then v=DIFF; fi
    line "$v" "$1" "$o us" "$x us ($((x * 10 / (o + 1))) tenths of the original)"
  else
    line DIFF "$1" "$o" "$x"
  fi
  printf '%s\t%s\t%s\n' "$1" "$o us" "$(run excl "$1" i)" >>"$info"
}

cases="version
batch_returning_waits_for_reader batch_returning_then_insert_waits_for_reader
batch_returning_refused batch_returning_several_rows_waits_for_reader
finalize_leaked_returning_waits_for_reader finalize_leaked_returning_refused
two_returning_wait_for_reader two_returning_refused checkpoint_pragma_events
checkpoint_pragma_events_waiting checkpoint_pragma_status_run
busy_timeout_pragma_events busy_timeout_text_calls_function
busy_timeout_text_calls_function_with_handler
create_table_as_with_busy_timeout_text_waits_for_reader
create_table_as_waits_for_reader interrupt_after_spill
interrupt_after_spill_in_transaction control_interrupt_long_insert
spill_in_transaction_calls_handler steps_waiting_for_writer steps_waiting_for_reader
rowid_after_refused_writes interrupt_from_busy_handler
interrupt_from_busy_handler_commit function_writes_other_file_while_waiting
busy_timeout_lengths authorizer_table_info_waiting authorizer_select_waiting
authorizer_table_info_no_wait table_info_refused
prepare_tail_one_more prepare_tail_two_more prepare_tail_nothing_more
progress_calls_with_interrupt_handle progress_calls_handle_taken_later
progress_limit_small_statements_with_handle progress_limit_one_statement_with_handle
collation_never_registered collation_registered_when_needed
collation_removed_then_needed_again collation_needed_in_batch
collation_needed_waiting close_with_leaked_statement
close_in_transaction_beside_reader
backup_file_bytes backup_file_bytes_wal_source backup_file_bytes_over_larger_file
backup_malformed_schema backup_malformed_schema_opened_before
backup_source_interrupted backup_destination_interrupted
backup_source_in_write_transaction backup_source_shrinks_between_steps
backup_empty_source backup_read_only_destination backup_destination_max_page_count
auto_extension_trace auto_extension_trace_replaced auto_extension_progress
auto_extension_progress_then_interrupt_handle auto_extension_progress_removed
auto_extension_hooks auto_extension_error auto_extension_panic
control_vtab_transactions vtab_commit_waits_for_reader
vtab_autocommit_waits_for_reader vtab_returning_waits_for_reader
vtab_commit_refused_then_again vtab_autocommit_refused
vtab_autocommit_waits_for_writer
threads_readers_and_writers threads_connections_change_threads
threads_interrupt_reaches_one_connection threads_batch_returning_beside_readers"
times="time_writes_no_idle_connection time_writes_100_idle_connections
time_writes_400_idle_connections time_wal_writes_100_idle_connections
time_long_batch time_long_batch_10000 time_long_batch_50000 time_prepare_with_collation_needed_and_authorizer
time_wal_two_writers_in_turns"

# (the limit of 25 minutes for the part: many hanging cases must not end it
# without results)
late() {
  [ "$SECONDS" -lt 1300 ] && return 1
  echo "out of time: $1 did not run"
  broken=1
}

for c in $times; do
  late "$c" || timed "$c"
done
for c in $cases; do
  late "$c" ||
    report "$c" "$(run orig "$c" o1)" "$(run orig "$c" o2)" "$(run ox "$c" x1)" "$(run ox "$c" x2)"
done
echo "--- info (the original on unix and on unix-excl, not judged)"
cat "$info"
exit $broken
