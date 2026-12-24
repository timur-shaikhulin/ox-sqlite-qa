#!/usr/bin/env bash
# Fourth variant hunt, files: descriptors, locks, journals, what a crash leaves,
# temporary files and the names of files.
# Writes $RESULTS_DIR/files.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
# Names that begin with control_ are expected to be SAME.
#
# probe/ is one program over rusqlite 0.44.0 with the original SQLite 3.55.0
# and over ox-rusqlite. Each case runs in its own process and directory, twice
# on each engine. The original opens files with the VFS "unix" by name (QA_VFS),
# as rusqlite's own build does, ox-rusqlite with its default, "unix-excl", which
# stands for the same here; a case that names a VFS names it on both. Another
# process takes part only when the first has closed the file, where SQLite
# refuses it as well, or with a VFS (or nolock, immutable) that lets it in:
# the documented "one process per file" is not what is compared.
#
# The time of the timed case is in $RESULTS_DIR/times.txt.
# Exit 1 when the original does not get through a case: the case is wrong then,
# whatever its verdict.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}" "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'chmod -R u+rwX "$work" 2>/dev/null || true; rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/files.tsv"
: >"$tsv"
: >"$RESULTS_DIR/times.txt"
broken=0
note() { printf 'SKIPPED %s: %s\n' "$1" "$2" | tee -a "$RESULTS_DIR/skipped.txt"; }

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
}

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"

cp -r "$here/probe" "$work/probe-orig"
cp -r "$here/probe" "$work/probe-ox"
echo 'rusqlite = "=0.44.0"' >>"$work/probe-orig/Cargo.toml"
echo "rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\" }" >>"$work/probe-ox/Cargo.toml"

SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
  RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" \
  CARGO_TARGET_DIR="$work/target-orig" \
  timeout -k 10 400 cargo build --release --manifest-path "$work/probe-orig/Cargo.toml"
CARGO_TARGET_DIR="$work/target-ox" \
  timeout -k 10 700 cargo build --release --manifest-path "$work/probe-ox/Cargo.toml"
orig="$work/target-orig/release/files-probe"
ox="$work/target-ox/release/files-probe"

run() { # ENGINE CASE TAG
  local dir="$work/run/$2-$3" out rc=0 bin=$orig limit=30
  mkdir -p "$dir"
  [ "$1" = orig ] || bin=$ox
  case $2 in
    time_*) limit=120 ;;
    threads_*) limit=60 ;;
  esac
  out=$(
    # (what the case runs under; the variables of the caller must not matter)
    unset QA_VFS SQLITE_TMPDIR TMPDIR
    if [ "$1" = orig ]; then export QA_VFS=unix; fi
    umask 022
    case $2 in
      descriptors_run_out_*) ulimit -n 64 ;;
      descriptors_leaked) ;;
      descriptors_*) ulimit -n 256 ;;
      file_size_limit)
        trap '' XFSZ
        ulimit -f 200
        ;;
    esac
    exec timeout -k 5 "$limit" "$bin" "$2" "$dir" 2>"$dir.err"
  ) || rc=$?
  if [ "$rc" = 124 ] || [ "$rc" = 137 ]; then
    out="exit=$rc (no end within $limit s) $out"
  elif [ "$rc" -ne 0 ]; then
    # (the panic's message: the line after "panicked at FILE")
    out="exit=$rc $out $(grep -m1 -A1 'panicked at' "$dir.err" | tail -n 1 || true)"
  fi
  case $2 in time_*) printf '%s %s: %s\n' "$2" "$3" "$(head -c 300 "$dir.err")" >>"$RESULTS_DIR/times.txt" ;; esac
  # (a message may name the case's directory, which differs between runs)
  out=${out//"$dir"/DIR}
  chmod -R u+rwX "$dir" 2>/dev/null || true
  rm -rf "$dir"
  printf '%s' "$out" | tr '\t\n' '  '
}

cases="control_version control_other_process_after_close
  shm_read_only_beside_writer shm_not_writable_beside_writer
  descriptors_150_databases descriptors_70_wal_databases descriptors_leaked
  descriptors_run_out_write descriptors_run_out_open
  wal_hard_link_after_truncate wal_renamed_after_truncate wal_renamed_checkpointed_log_left
  wal_renamed_with_its_log wal_two_hard_linked_snapshots
  wal_two_hard_linked_snapshots_immutable
  vfs_unix_excl_wal_files vfs_unix_excl_wal_directory_not_writable vfs_unknown
  vfs_dotfile_and_none_wal vfs_dotfile_two_engines vfs_dotfile_lock_left_by_a_crash
  fork_child_opens_anew
  temp_store_directory_of_other_connection temp_store_directory_missing
  temp_file_in_sqlite_tmpdir temp_file_next_directory_when_one_is_gone
  temp_directory_set_after_first_connection database_without_a_name
  super_journal_there super_journal_there_attached super_journal_gone
  super_journal_name_damaged two_files_commit_refused_by_reader two_files_commit_journal_modes
  crash_in_transaction crash_after_commit crash_wal_in_transaction
  crash_beside_open_connection crash_beside_read_only_connection
  files_after_each_journal_mode files_locking_mode_exclusive
  files_wal_locking_mode_exclusive files_wal_then_locking_mode_exclusive
  files_journal_size_limit files_persistent_wal files_chunk_size files_size_hint
  files_powersafe_overwrite
  moved_as_the_engine_sees_it directory_renamed written_over_while_open
  journal_removed_in_transaction wal_files_removed_while_open
  journal_cannot_be_removed directory_not_readable hot_journal_not_readable_or_not_writable
  wal_not_readable_or_not_writable modes_of_new_files modes_of_new_database
  side_files_are_symlinks side_files_are_directories special_files odd_sizes file_size_limit
  nolock_beside_writer nolock_wal immutable_beside_writer
  relative_name_and_changed_directory current_directory_removed name_in_proc_self_fd
  path_of_the_connection open_flags_and_uri_modes
  journal_of_other_engine_is_not_hot reader_of_other_engine_holds_back_commit
  threads_attached_delete threads_attached_persist threads_attached_dotfile
  in_dev_shm time_open_after_many_left_logs"
# (file modes do not bind root)
as_root=" shm_not_writable_beside_writer vfs_unix_excl_wal_directory_not_writable
 journal_cannot_be_removed directory_not_readable hot_journal_not_readable_or_not_writable
 wal_not_readable_or_not_writable "
for c in $cases; do
  if [ "$(id -u)" = 0 ] && grep -qw -- "$c" <<<"$as_root"; then
    note "$c" "needs a user that is not root"
    continue
  fi
  # (the limit of the part is 45 minutes)
  if [ "$SECONDS" -gt 2000 ]; then
    note "$c" "out of time"
    broken=1
    continue
  fi
  o1=$(run orig "$c" o1)
  o2=$(run orig "$c" o2)
  report "$c" "$o1" "$o2" "$(run ox "$c" x1)" "$(run ox "$c" x2)"
  case "$o1$o2" in *exit=*) echo "the original did not finish the case $c"; broken=1 ;; esac
done
exit $broken
