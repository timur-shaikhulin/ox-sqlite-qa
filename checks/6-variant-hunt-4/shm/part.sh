#!/usr/bin/env bash
# Fourth variant hunt, the WAL index that the library instances of a process
# share (new in ox-sqlite 0.2.16), and their locks. Two probes, each case in a
# process and directory of its own, twice on each engine:
#   probe      rusqlite 0.44.0 (original SQLite) against ox-rusqlite. There a
#              file has an instance of its own as a main database, and belongs
#              to its connection's instance when it is attached: the cases
#              open a file in both ways.
#   probe-api  the C API of the original against `Library` values of ox-sqlite
#              (api_ before the case's name).
# Writes $RESULTS_DIR/shm.tsv: SAME|DIFF|FLAKY, case, original, ox-sqlite.
# Names that begin with control_ (or api_control_) are expected to be SAME.
#
# The original is this repository's library, the same 3.55.0 with the options
# ox-sqlite was translated with. That library's default VFS is "unix-excl",
# which does not share a WAL index through a file; ox-sqlite's default now
# stands for "unix" inside the process. So the original opens its files with
# the VFS "unix" by name (QA_VFS for the first probe, a constant in the
# second), and ox-sqlite with its default.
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
tsv="$RESULTS_DIR/shm.tsv"
: >"$tsv"

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR")
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"

features='["functions", "hooks", "backup", "blob"]'
cp -r "$here/probe" "$work/probe-orig"
cp -r "$here/probe" "$work/probe-ox"
cp -r "$here/probe-api" "$work/probe-api"
echo "rusqlite = { version = \"=0.44.0\", features = $features }" >>"$work/probe-orig/Cargo.toml"
echo "rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = $features }" >>"$work/probe-ox/Cargo.toml"
printf '\n[dependencies]\nox-sqlite = { path = "%s" }\n' "$ox_crate" >>"$work/probe-api/Cargo.toml"

SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
  RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" \
  CARGO_TARGET_DIR="$work/target-orig" \
  timeout -k 10 600 cargo build --release --manifest-path "$work/probe-orig/Cargo.toml"
CARGO_TARGET_DIR="$work/target-ox" \
  timeout -k 10 900 cargo build --release --features ox --manifest-path "$work/probe-ox/Cargo.toml"
QA_ORIG_LIB_DIR="$root/build/orig" CARGO_TARGET_DIR="$work/target-ox" \
  timeout -k 10 900 cargo build --release --manifest-path "$work/probe-api/Cargo.toml"
orig="$work/target-orig/release/shm-probe"
ox="$work/target-ox/release/shm-probe"
api="$work/target-ox/release/shm-api-probe"

run() { # ENGINE CASE TAG
  local dir="$work/run/$2-$3" out rc=0 limit=20
  case $2 in threads_*|time_*) limit=60 ;; esac
  mkdir -p "$dir"
  case $1-$2 in
    orig-api_*) out=$(timeout -k 5 $limit "$api" orig "${2#api_}" "$dir" 2>"$dir.err") || rc=$? ;;
    ox-api_*) out=$(timeout -k 5 $limit "$api" ox "${2#api_}" "$dir" 2>"$dir.err") || rc=$? ;;
    orig-*) out=$(QA_VFS=unix timeout -k 5 $limit "$orig" "$2" "$dir" 2>"$dir.err") || rc=$? ;;
    ox-*) out=$(env -u QA_VFS timeout -k 5 $limit "$ox" "$2" "$dir" 2>"$dir.err") || rc=$? ;;
  esac
  # (numbers that are not judged, for the log)
  sed -n "s/^note:/note: $1 $2:/p" "$dir.err" >&2
  if [ "$rc" -eq 124 ] || [ "$rc" -eq 137 ]; then
    out="exit=$rc no result in $limit s $out"
  elif [ "$rc" -ne 0 ]; then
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
}

cases="control_once_same_instance control_once_wal_reader control_attached_sees_commits
once_insert_refused once_insert_waits once_update_refused once_trigger_refused
once_batch_refused once_cached_statement_refused once_returning_refused
once_attached_writer_refused once_two_attached_refused once_hard_link_refused
once_exclusive_mode_refused once_second_file_refused
once_explicit_commit once_savepoint_release pending_keeps_readers_out
busy_snapshot one_writer
checkpoint_modes_idle checkpoint_modes_with_reader checkpoint_modes_with_newest_reader
checkpoint_modes_with_writer checkpoint_waits_for_reader
restart_then_short_log growth_and_rollback spill_and_rollback spill_and_savepoint
old_snapshot_many_commits open_query_and_checkpoint
leave_wal_refused enter_wal_seen last_close_log last_close_shm file_made_again
dropped_in_transaction exclusive_locking_mode schema_changes_seen vacuum
backup_into_the_file blob_and_foreign_update wal_hook_pages busy_handler_calls
crossed_files_wal crossed_files_journal hard_link_journal symbolic_link_wal
read_only_attached three_instances
recovery_by_attached recovery_with_garbage_index recovery_of_a_torn_log page_sizes
old_connection_after_rename
api_control_serialized_second_reader api_control_single_one_library
api_control_external_reader_one_library
api_single_second_reader api_single_no_other_reader api_single_second_writer
api_single_checkpoints api_external_reader api_data_version
api_checkpoint_modes_idle api_checkpoint_modes_with_old_reader api_checkpoint_modes_with_writer
api_persistent_log api_snapshot_open api_snapshot_after_checkpoint
api_snapshot_held_and_checkpoint api_eight_libraries api_all_read_marks
threads_counter_wal threads_counter_journal threads_sum_is_constant
threads_checkpoints_and_readers threads_snapshot_stays
threads_open_write_close_wal threads_open_write_close_journal
threads_two_files_wal threads_two_files_journal threads_readers_do_not_refuse_the_writer"
times="time_alternate_wal time_alternate_journal time_write_read_other time_reads_no_writer
time_small_commits_long_log time_checkpoint_loop time_large_transactions"

# (the limit of 35 minutes for the part: many hanging cases must not end it
# without results; one case takes 6 minutes at the most)
late() {
  [ "$SECONDS" -lt 1650 ] && return 1
  echo "out of time: $1 did not run"
  broken=1
}

for c in $cases; do
  late "$c" ||
    report "$c" "$(run orig "$c" o1)" "$(run orig "$c" o2)" "$(run ox "$c" x1)" "$(run ox "$c" x2)"
done
for c in $times; do
  late "$c" || timed "$c"
done
exit $broken
