#!/usr/bin/env bash
# Builds three binaries from probe/:
#   orig     - rusqlite 0.44.0 linked against libsqlite3_orig.a
#   ox       - ox-rusqlite (default features: 0.2.27 folder locking)
#   ox_locks - ox-rusqlite with features = ["byte_range_locks"]
#
# Runs Group 1 (brl_*) comparing orig vs ox_locks, and Group 2 (fld_*)
# comparing orig vs ox, each case twice in its own fresh directory.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${ORIG_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/linux.tsv"
: >"$tsv"

export OX_SQLITE_REPO=${OX_SQLITE_REPO:-timur-shaikhulin/ox-sqlite}
oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib" "$work/run" "$work/out"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
export SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1

declare -A dep flags
dep[orig]='rusqlite = { version = "=0.44.0" }'
dep[ox]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\" }"
dep[ox_locks]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [\"byte_range_locks\"] }"
flags[orig]="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl"
flags[ox]=""
flags[ox_locks]=""

for e in orig ox ox_locks; do
  cp -r "$here/probe" "$work/probe-$e"
  echo "${dep[$e]}" >>"$work/probe-$e/Cargo.toml"
done

build() { # ENGINE
  RUSTFLAGS="${flags[$1]}" CARGO_TARGET_DIR="$work/target-$1" \
    timeout -k 10 900 cargo build --release --bin lock-probe --manifest-path "$work/probe-$1/Cargo.toml"
}

build orig &
b1=$!
build ox &
b2=$!
build ox_locks
wait "$b1" "$b2"

orig_bin="$work/target-orig/release/lock-probe"
ox_bin="$work/target-ox/release/lock-probe"
ox_locks_bin="$work/target-ox_locks/release/lock-probe"

run() { # ENGINE CASE TAG
  local dir="$work/run/$2-$3" out rc=0
  local other_ox="$ox_bin" other_locks="$ox_locks_bin"
  [ "$1" != orig ] || { other_ox="$orig_bin"; other_locks="$orig_bin"; }
  mkdir -p "$dir"
  (
    unset SQLITE_TMPDIR TMPDIR TZ
    umask 022
    ORIG_BIN="$orig_bin" OX_BIN="$other_ox" OX_LOCKS_BIN="$other_locks" \
      ENGINE_MODE="$1" \
      timeout -k 5 90 "$work/target-$1/release/lock-probe" "$2" "$dir" >"$dir.out" 2>"$dir.err"
  ) || rc=$?
  out=$(cat "$dir.out")
  [ "$rc" = 0 ] || out="exit=$rc $out $(grep -m1 -A1 'panicked at' "$dir.err" | tail -n 1 || true)"
  if [ -s "$dir.err" ]; then
    head -c 1500 "$dir.err" | sed "s/^/$2 $3: /" >&2
  fi
  out=${out//"$dir"/DIR}
  rm -rf "$dir"
  printf '%s' "$out" | tr '\t\n' '  '
}

one() { # TARGET_OX_ENGINE CASE
  local eng=$1 c=$2 v o x o1 o2 x1 x2
  o1=$(run orig "$c" o1)
  x1=$(run "$eng" "$c" x1)
  o2=$(run orig "$c" o2)
  x2=$(run "$eng" "$c" x2)
  o=$o1 x=$x1
  if [ "$o1" != "$o2" ] || [ "$x1" != "$x2" ]; then
    v=FLAKY
    [ "$o1" = "$o2" ] || o="$o1 || $o2"
    [ "$x1" = "$x2" ] || x="$x1 || $x2"
  elif [ "$o1" = "$x1" ]; then v=SAME
  else v=DIFF
  fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$c" "$o" "$x" >"$work/out/$c"
}

brl_cases="brl_control_version
  brl_close_trap_same_path brl_close_trap_spilled_same_path brl_close_trap_spilled_then_conn2_queries
  brl_close_trap_symlink brl_close_trap_hardlink brl_close_trap_readonly
  brl_close_trap_attach_mem_unix brl_close_trap_attach_mem_default
  brl_close_trap_ro_first_shared_lock brl_close_trap_ro_hold_then_rw_drop
  brl_close_trap_rw_then_ro_same_proc brl_close_trap_spilled_symlink_no_query brl_close_trap_two_writers_one_drops
  brl_interop_delete_concurrent_writers brl_interop_truncate_concurrent_writers brl_interop_persist_concurrent_writers
  brl_interop_shared_blocks_orig_writer brl_interop_orig_shared_blocks_ox_locks
  brl_interop_spilled_blocks_orig_reader brl_interop_orig_spilled_blocks_ox_locks_reader
  brl_interop_exclusive_both_directions brl_interop_orig_shell_turns
  brl_interop_ro_allows_concurrent_orig_read brl_interop_default_excl_blocks_orig brl_interop_vacuum_after_orig_writes
  brl_crash_ox_locks_recovered_by_orig_delete brl_crash_ox_locks_recovered_by_orig_truncate brl_crash_ox_locks_recovered_by_orig_persist
  brl_crash_orig_recovered_by_ox_locks_rw brl_crash_orig_recovered_by_ox_locks_ro
  brl_handoff_ox_clean_close_all_modes_to_ox_locks brl_handoff_ox_exit_without_close_to_ox_locks
  brl_handoff_ox_sigkill_spilled_to_ox_locks brl_handoff_ox_sigkill_spilled_ro_then_rw_ox_locks
  brl_handoff_ox_sigkill_persist_cold_to_ox_locks brl_handoff_ox_sigkill_wal_to_ox_locks
  brl_handoff_ox_locks_wal_clean_to_orig brl_handoff_ox_sigkill_0223_link_to_ox_locks
  brl_long_name_247_interop brl_attach_spilled_sigkill_ox_locks_recovered_by_orig
  brl_interop_locking_mode_exclusive_and_normal brl_interop_hardlink_orig_writer_blocked
  brl_interop_wal_sigkill_ox_locks_recovered_by_orig brl_interop_wal_sigkill_orig_recovered_by_ox_locks
  brl_interop_rw_close_while_ro_holds_shared brl_handoff_ox_linked_jrn_sigkill_to_ox_locks
  brl_wal_inproc_attach_and_ro"

fld_cases="fld_attach_commit_rollback_spilled fld_attach_savepoint_partial_rollback
  fld_attach_sigkill_spilled_both_reopen_together fld_attach_sigkill_spilled_reopen_a_then_b_separate
  fld_attach_sigkill_spilled_reopen_b_then_a_separate fld_attach_sigkill_spilled_reopen_a_close_then_b
  fld_attach_sigkill_three_dbs_spilled fld_attach_ro_on_crashed_pair
  fld_attach_same_db_twice_no_deadlock fld_attach_different_journal_modes
  fld_mode_delete_wal_delete fld_mode_delete_memory_delete fld_mode_delete_off_delete
  fld_mode_truncate_to_delete fld_mode_persist_to_delete
  fld_mode_persist_sigkill_idle_and_spilled fld_mode_truncate_sigkill_idle_and_spilled
  fld_vacuum_all_modes_and_vacuum_into fld_vacuum_spilled_sigkill_after
  fld_old_0223_hot_journal_rw fld_old_0223_hot_journal_ro_then_rw
  fld_old_0223_empty_link_rw fld_old_0223_empty_link_ro_then_rw
  fld_old_0223_cold_journal_rw fld_old_0223_moved_with_db_rw
  fld_doc_snippet_spilled_sigkill fld_doc_snippet_exit_without_close
  fld_doc_snippet_linked_jrn_exit fld_doc_snippet_persist_spilled_sigkill
  fld_long_names_230_to_248 fld_long_name_247_hot_journal_recovery
  fld_umask_077_crash_and_reopen fld_symlink_db_across_dirs_crash
  fld_hardlink_db_sequential_delete_mode fld_mtime_zero_nsec_recent_hot_journal
  fld_vfs_unix_turns_with_orig_shell fld_ro_connection_sees_orig_writes
  fld_recheck_backup_restored_after_kill fld_recheck_moved_with_journal_after_kill
  fld_recheck_folder_and_file_rotated fld_recheck_killed_then_readers fld_recheck_ro_after_rw_close
  fld_two_ox_procs_vfs_unix_concurrent_writers fld_copy_r_after_sigkill_same_and_other_dir
  fld_ro_dir_read_and_memory_write fld_attach_inproc_conflict_and_rollback
  fld_attach_sigkill_then_one_restored_from_backup fld_symlink_dir_to_db_crash_reopen_real
  fld_mtime_zero_nsec_recent_hot_journal_zero_busy"

ran=()
for c in $brl_cases; do
  if [ -n "${ONLY_RE:-}" ] && ! [[ "$c" =~ $ONLY_RE ]]; then continue; fi
  ran+=("$c")
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  one ox_locks "$c" &
done
for c in $fld_cases; do
  if [ -n "${ONLY_RE:-}" ] && ! [[ "$c" =~ $ONLY_RE ]]; then continue; fi
  ran+=("$c")
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  one ox "$c" &
done
wait

broken=0
for c in "${ran[@]}"; do
  if [ ! -s "$work/out/$c" ]; then
    echo "no result of the case $c"
    broken=1
    continue
  fi
  tee -a "$tsv" <"$work/out/$c"
  case $(cut -f3 "$work/out/$c") in
    *exit=* | *"no answer"* | *"setup "* | *"setup:"* | *panicked*)
      echo "the original did not finish the case $c"
      broken=1
      ;;
  esac
done
exit $broken
