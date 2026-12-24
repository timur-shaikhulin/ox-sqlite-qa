#!/usr/bin/env bash
# Fifth variant hunt, files: locks and logs beside forked processes, what stays
# when a process ends or an open fails, read-only indexes, files that replace
# others (the code that fixed the issues 105, 110, 111, 114, 122, 128, 130).
# Writes $RESULTS_DIR/files.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
# Names that begin with control_ are expected to be SAME.
#
# probe/ is one program over rusqlite 0.44.0 with the original SQLite 3.55.0
# and over ox-rusqlite. Each case runs in its own process and directory, twice
# on each engine. The original opens files with the VFS "unix" by name (QA_VFS),
# as rusqlite's own build does, ox-rusqlite with its default, which stands for
# the same inside a process; a case in which processes share a file names
# "unix" on both. ox-sqlite's documented "one process per file" is not what is
# compared: where another process may be refused for it, the case takes both
# answers for one (wal_reader_*), or the first process has closed or ended.
#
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

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib" "$work/run" "$work/out"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"

cp -r "$here/probe" "$work/probe-orig"
cp -r "$here/probe" "$work/probe-ox"
echo 'rusqlite = { version = "=0.44.0", features = ["functions"] }' >>"$work/probe-orig/Cargo.toml"
echo "rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [\"functions\"] }" >>"$work/probe-ox/Cargo.toml"

SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
  RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" \
  CARGO_TARGET_DIR="$work/target-orig" \
  timeout -k 10 400 cargo build --release --manifest-path "$work/probe-orig/Cargo.toml"
CARGO_TARGET_DIR="$work/target-ox" \
  timeout -k 10 700 cargo build --release --manifest-path "$work/probe-ox/Cargo.toml"
orig="$work/target-orig/release/files5-probe"
ox="$work/target-ox/release/files5-probe"

run() { # ENGINE CASE TAG
  local dir="$work/run/$2-$3" out rc=0 bin=$orig limit=90
  mkdir -p "$dir"
  [ "$1" = orig ] || bin=$ox
  # (output to a file: a process that hangs after the case would keep a pipe open)
  (
    # (what the case runs under; the variables of the caller must not matter)
    unset QA_VFS SQLITE_TMPDIR TMPDIR
    if [ "$1" = orig ]; then export QA_VFS=unix; fi
    umask 022
    case $2 in
      descriptors_*) ulimit -n 256 ;;
      failed_opens_*) ulimit -n 64 ;;
    esac
    exec timeout -k 5 "$limit" "$bin" "$2" "$dir" >"$dir.out" 2>"$dir.err"
  ) || rc=$?
  # (what the case forked and left, which has the directory in its arguments)
  pkill -9 -f -- "$dir" || true
  out=$(cat "$dir.out")
  if [ "$rc" = 124 ] || [ "$rc" = 137 ]; then
    out="exit=$rc (no end within $limit s) $out"
  elif [ "$rc" -ne 0 ]; then
    # (the panic's message: the line after "panicked at FILE")
    out="exit=$rc $out $(grep -m1 -A1 'panicked at' "$dir.err" | tail -n 1 || true)"
  fi
  if [ -s "$dir.err" ]; then
    head -c 1500 "$dir.err" | sed "s/^/$2 $3: /" >&2
  fi
  # (a message may name the case's directory, which differs between runs)
  out=${out//"$dir"/DIR}
  chmod -R u+rwX "$dir" 2>/dev/null || true
  rm -rf "$dir" || true
  printf '%s' "$out" | tr '\t\n' '  '
}

one() { # CASE: its line of the table, in a file of its own
  local v o x o1 o2 x1 x2
  o1=$(run orig "$1" o1)
  x1=$(run ox "$1" x1)
  o2=$(run orig "$1" o2)
  x2=$(run ox "$1" x2)
  o=$o1 x=$x1
  if [ "$o1" != "$o2" ] || [ "$x1" != "$x2" ]; then
    v=FLAKY
    [ "$o1" = "$o2" ] || o="$o1 || $o2"
    [ "$x1" = "$x2" ] || x="$x1 || $x2"
  elif [ "$o1" = "$x1" ]; then v=SAME
  else v=DIFF
  fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$1" "$o" "$x" >"$work/out/$1"
}

cases="control_version control_fork_before_first_open control_child_ends_in_transaction
  child_closes_wal grandchild_closes_wal grandchild_closes_wal_after_restart
  orphan_closes_wal_after_parents_commits child_closes_in_parents_read
  child_closes_wal_then_exclusive_process
  daemon_opens_anew_delete daemon_opens_anew_wal
  daemon_closes_then_opens_delete daemon_closes_then_opens_wal
  daemon_goes_on_with_connection_delete daemon_goes_on_with_connection_wal
  orphan_beside_next_process_delete orphan_beside_next_process_wal orphan_beside_hot_journal
  parent_closes_child_stays_delete parent_closes_child_stays_wal
  child_opens_and_closes_in_parents_read workers_open_anew child_changes_directory
  fork_beside_running_call_same_file fork_beside_running_call_other_file
  unused_connection_in_both started_program_inherits_nothing
  processes_in_turn_delete processes_in_turn_wal processes_in_turn_wal_without_closing
  waiting_process_after_close waiting_process_after_end
  wal_reader_other_process wal_reader_readonly_shm_other_process
  wal_reader_mode_ro_other_process wal_reader_files_not_writable_other_process
  readonly_shm_after_the_writer_left readonly_shm_beside_writer_writes readonly_shm_alone
  readonly_shm_long_log
  descriptors_attached_wal_many failed_opens_without_descriptors failed_open_of_unreadable_log
  symbolic_links_switched directory_replaced_wal"
# (one after the other, when nothing else runs)
timed="time_open_beside_many_open"
# (file modes do not bind root)
as_root=" wal_reader_files_not_writable_other_process failed_open_of_unreadable_log "

todo=()
for c in $cases; do
  if [ "$(id -u)" = 0 ] && [[ $as_root == *" $c "* ]]; then
    echo "SKIPPED $c: needs a user that is not root" | tee -a "$RESULTS_DIR/skipped.txt"
    continue
  fi
  todo+=("$c")
done
for c in "${todo[@]}"; do
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  one "$c" &
done
wait
for c in $timed; do
  one "$c"
  todo+=("$c")
done

broken=0
for c in "${todo[@]}"; do
  if [ ! -s "$work/out/$c" ]; then
    echo "no result of the case $c"
    broken=1
    continue
  fi
  tee -a "$tsv" <"$work/out/$c"
  case $(cut -f3 "$work/out/$c") in
    *exit=* | *"no answer"* | *"setup "* | *panic*)
      echo "the original did not finish the case $c"
      broken=1
      ;;
  esac
done
exit $broken
