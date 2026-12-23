#!/usr/bin/env bash
# Third variant hunt, ox-rusqlite against rusqlite 0.44.0: one probe over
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

features='["functions", "hooks", "trace", "backup", "blob", "collation"]'
cp -r "$here/probe" "$work/probe-orig"
cp -r "$here/probe" "$work/probe-ox"
echo "rusqlite = { version = \"=0.44.0\", features = $features }" >>"$work/probe-orig/Cargo.toml"
echo "rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = $features }" >>"$work/probe-ox/Cargo.toml"

SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
  RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" \
  CARGO_TARGET_DIR="$work/target-orig" \
  timeout -k 10 600 cargo build --release --manifest-path "$work/probe-orig/Cargo.toml"
CARGO_TARGET_DIR="$work/target-ox" \
  timeout -k 10 900 cargo build --release --manifest-path "$work/probe-ox/Cargo.toml"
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
handler_begin_immediate handler_insert handler_insert_returning handler_delete_no_match
handler_commit handler_release_savepoint handler_select handler_read_then_write
handler_create_table handler_drop_table handler_user_version handler_journal_mode
handler_vacuum handler_temp_table handler_reindex handler_blob_open handler_blob_close
handler_wal_insert_with_reader handler_wal_insert_with_writer handler_wal_snapshot
handler_wal_checkpoint_passive handler_wal_checkpoint_truncate handler_wal_checkpoint_pragma
handler_wal_journal_mode busy_handler_ends_the_reader
interrupt_begin_immediate_wait interrupt_commit_wait interrupt_insert_wait_for_writer
interrupt_insert_wait_for_reader interrupt_pragma_read_wait
interrupt_between_returning_rows interrupt_between_returning_rows_in_transaction
interrupt_idle_then_checkpoint interrupt_idle_then_statement interrupt_from_update_hook
interrupt_from_trace interrupt_from_authorizer interrupt_from_function_no_reader
interrupt_from_function_with_reader
changes_after_busy_insert changes_after_busy_delete
changes_after_commit_hook_refuses_with_reader control_changes_commit_hook_allows_with_reader
changes_after_deferred_fk_with_reader changes_after_constraint_with_reader
changes_after_or_fail_with_reader
open_select_failed_insert open_select_failed_ddl open_select_failed_drop
trace_waiting_select trace_waiting_begin_immediate trace_waiting_insert
trace_waiting_insert_for_reader control_trace_insert_no_wait status_run_waiting_insert
commit_hook_calls_autocommit_wait commit_hook_calls_commit_wait
pragma_busy_timeout_trace pragma_busy_timeout_authorizer pragma_busy_timeout_denied
own_transaction_hidden exclusive_locking_reader_write_runs_once
returning_state_after_first_row returning_dropped_after_first_row returning_commit_refused
one_thread_reader_and_writer one_thread_wal_snapshot
panic_scalar panic_aggregate_init panic_aggregate_step panic_aggregate_finalize
panic_collation panic_update_hook panic_rollback_hook panic_wal_hook panic_trace
panic_authorizer panic_busy_handler
batch_select_calls_function batch_select_error_in_second_row batch_incremental_vacuum
batch_returning control_batch_writes
blob_trace_second_connection blob_authorizer_second_connection blob_commit_hook_refuses
blob_close_waits_for_reader blob_dropped_with_reader blob_open_state
blob_and_insert_with_reader blob_expired_by_update blob_in_savepoint_rolled_back
backup_source_denies_pragma backup_trace backup_source_written_between_steps
backup_source_written_by_other_connection backup_to_memory_other_page_size
backup_unknown_names backup_destination_in_transaction backup_source_exclusively_locked
backup_from_temp backup_dropped_midway backup_destination_read_between_steps
cache_parameters_cleared cache_partly_read_then_drop_table
cache_star_after_other_connection_adds_column kept_statement_after_schema_change_with_reader
cache_capacity_and_discard
transaction_commit_fails_with_reader drop_behavior_commit_with_reader drop_behaviors
savepoints_nested savepoint_release_fails_with_reader rollback_with_open_select
shared_memory_table_locked shared_memory_schema_locked shared_memory_lifetime
shared_memory_hooks_and_functions memdb_writer_waits_for_reader
threads_immediate_counter threads_update_returning threads_wal_sum_is_constant
threads_open_write_close threads_blob_writes threads_backup_while_writing
threads_shared_memory"
times="time_backup_one_page_steps time_backup_100_page_steps time_insert_no_reader
time_wal_insert_with_reader time_blob_loop_second_connection time_returning_loop
time_select_with_interrupt_handle"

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
