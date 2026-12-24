#!/usr/bin/env bash
# Fifth variant hunt, how ox-rusqlite waits for locks and runs statements:
# one probe over rusqlite 0.44.0 (original SQLite) and over ox-rusqlite. Each
# case runs in its own process and directory, twice on each engine; a case that
# gives no result in its time is told as that.
# Writes $RESULTS_DIR/waits.tsv: SAME|DIFF|FLAKY, case, original, ox-sqlite.
# Names that begin with control_ are expected to be SAME.
#
# The original is linked with this repository's library, the same 3.55.0 with
# the options ox-sqlite was translated with. It opens its files with the VFS
# "unix" by name (QA_VFS), ox-sqlite with its default, which stands for "unix"
# inside the process.
#
# Three builds of rusqlite: the plain one; one with its feature "session"
# (which makes its bindings from the library's header, with libclang); one with
# "unlock_notify", which changes how statements wait. ox-rusqlite always has
# sessions, so it has two.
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
tsv="$RESULTS_DIR/waits.tsv"
: >"$tsv"

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib" "$work/include" "$work/bin" "$work/out" "$work/run"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"

# probe NAME DEPENDENCY FEATURES : a copy of the probe over that rusqlite
probe() {
  cp -r "$here/probe" "$work/probe-$1"
  echo "rusqlite = { $2, features = [$3] }" >>"$work/probe-$1/Cargo.toml"
}
# (modern_sqlite: rusqlite's bindings for a library of this age, which
# serializing needs)
features='"functions", "hooks", "wal", "backup", "blob", "serialize", "modern_sqlite"'
orig_dep='version = "=0.44.0"'
ox_dep="package = \"ox-rusqlite\", path = \"$ox_rusqlite\""
probe orig-plain "$orig_dep" "$features"
probe orig-session "$orig_dep" "$features, \"session\""
probe orig-unlock "$orig_dep" "$features, \"unlock_notify\""
probe ox-plain "$ox_dep" "$features, \"session\""
probe ox-unlock "$ox_dep" "$features, \"unlock_notify\""

# build NAME LIMIT CARGO_ARGUMENTS...
build() {
  local name=$1 limit=$2
  shift 2
  CARGO_TARGET_DIR="$work/target-${name%%-*}" timeout -k 10 "$limit" \
    cargo build --release --manifest-path "$work/probe-$name/Cargo.toml" "$@" &&
    cp "$work/target-${name%%-*}/release/waits-probe" "$work/bin/$name"
}
build_orig() {
  SQLITE3_LIB_DIR="$work/lib" SQLITE3_INCLUDE_DIR="$work/include" \
    SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
    RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" \
    build "$@"
}
header() {
  local h="$root/build/src/amalgamation/sqlite3.h"
  if [ ! -f "$h" ]; then
    curl -fsSL --retry 3 -o "$work/amalgamation.zip" \
      "https://sqlite.org/$SQLITE_YEAR/sqlite-amalgamation-$SQLITE_VERNUM.zip" || return 1
    unzip -q -o -j "$work/amalgamation.zip" '*/sqlite3.h' -d "$work" || return 1
    h="$work/sqlite3.h"
  fi
  cp "$h" "$work/include/sqlite3.h"
}
clang_library() {
  compgen -G '/usr/lib/llvm-*/lib/libclang*.so*' | grep -qv 'libclang-cpp' && return 0
  sudo apt-get update -qq && sudo apt-get install -y -qq libclang-dev >/dev/null
}

broken=0
build_orig orig-plain 600
build_orig orig-unlock 600 --features with_unlock_notify
build ox-plain 900 --features with_session
build ox-unlock 900 --features with_unlock_notify
ln -s ox-plain "$work/bin/ox-session"
sessions=yes
if ! { header && clang_library && build_orig orig-session 600 --features with_session; }; then
  echo "rusqlite with sessions was not built: its cases do not run"
  sessions=no
  broken=1
fi

run() { # ENGINE BUILD CASE TAG
  local dir="$work/run/$3-$4" out rc=0 limit=20
  local -a vfs=(env -u QA_VFS)
  case $3 in
    threads_*|time_*) limit=60 ;;
    restore_from_*) limit=40 ;;
    unlock_*) limit=8 ;;
  esac
  [ "$1" = ox ] || vfs=(env QA_VFS=unix)
  mkdir -p "$dir"
  out=$("${vfs[@]}" timeout -k 5 $limit "$work/bin/$1-$2" "$3" "$dir" 2>"$dir.err") || rc=$?
  # (numbers that are not judged, for the log)
  sed -n "s/^note:/note: $1 $3:/p" "$dir.err" >&2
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

line() { # VERDICT CASE ORIGINAL OX
  printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4"
}

report() { # BUILD CASE
  local v o o1 o2 x x1 x2
  o1=$(run orig "$1" "$2" o1)
  x1=$(run ox "$1" "$2" x1)
  o2=$(run orig "$1" "$2" o2)
  x2=$(run ox "$1" "$2" x2)
  o=$o1 x=$x1
  if [ "$o1" != "$o2" ] || [ "$x1" != "$x2" ]; then
    v=FLAKY
    [ "$o1" = "$o2" ] || o="$o1 || $o2"
    [ "$x1" = "$x2" ] || x="$x1 || $x2"
  elif [ "$o" = "$x" ]; then v=SAME
  else v=DIFF
  fi
  line "$v" "$2" "$o" "$x"
}

least() { # OUTPUT... : the least us=N, or the first output that is not one
  local s m=
  for s in "$@"; do
    [[ $s =~ ^us=([0-9]+)$ ]] || { printf '%s' "$s"; return; }
    if [ -z "$m" ] || [ "${BASH_REMATCH[1]}" -lt "$m" ]; then m=${BASH_REMATCH[1]}; fi
  done
  printf '%s' "$m"
}

timed() { # BUILD CASE
  local o x v=SAME o1 o2 o3 x1 x2 x3
  # (in turns, so that a slow moment of the machine meets both)
  o1=$(run orig "$1" "$2" o1); x1=$(run ox "$1" "$2" x1)
  o2=$(run orig "$1" "$2" o2); x2=$(run ox "$1" "$2" x2)
  o3=$(run orig "$1" "$2" o3); x3=$(run ox "$1" "$2" x3)
  o=$(least "$o1" "$o2" "$o3")
  x=$(least "$x1" "$x2" "$x3")
  if [[ $o =~ ^[0-9]+$ && $x =~ ^[0-9]+$ ]]; then
    if [ "$x" -gt $((o * 3)) ] && [ "$x" -gt $((o + 20000)) ]; then v=DIFF; fi
    line "$v" "$2" "$o us" "$x us ($((x * 10 / (o + 1))) tenths of the original)"
  else
    line DIFF "$2" "$o" "$x"
  fi
}

cases="control_version control_insert_waits
handler_again_after_no handler_again_after_no_insert
backup_source_calls backup_destination_calls
restore_into_locked_calls restore_from_locked_in_time
returning_calls_counted_on blob_calls_counted_on
checkpoint_all_waits_twice checkpoint_all_second_refused
mid_rows mid_rows_refused mid_rows_with_function mid_rows_in_transaction mid_returning
mid_insert_select mid_insert_select_refused mid_insert_select_in_transaction
mid_update mid_create_table_as
drop_reader_in_function drop_reader_in_function_wait drop_reader_in_update_hook
drop_reader_in_function_before_commit drop_reader_in_busy_handler
drop_far_reader_in_function drop_far_reader_in_function_wait drop_far_reader_in_update_hook"
for op in begin_exclusive vacuum journal_mode_wal backup_into restore_into \
  checkpoint_full checkpoint_restart checkpoint_truncate checkpoint_pragma; do
  cases+=" keeps_$op keeps_${op}_attached"
done
for op in select cursor fresh_prepare blob user_version serialize backup_source; do
  cases+=" pending_far_$op pending_near_$op"
done
for op in begin_exclusive cache_flush tx_commit tx_drop_commit savepoint_commit \
  fts5_insert rtree_insert backup_destination restore backup_source serialize \
  vacuum_into integrity_check attach fresh_prepare fresh_table_exists \
  fresh_column_metadata; do
  cases+=" refused_$op released_$op interrupt_$op refused_${op}_attached released_${op}_attached"
done
session_cases="drop_reader_in_apply_filter
idle_interrupt_apply idle_interrupt_changeset idle_interrupt_patchset idle_interrupt_diff
idle_interrupt_backup idle_interrupt_restore"
for op in apply changeset patchset diff; do
  session_cases+=" refused_$op released_$op interrupt_$op refused_${op}_attached released_${op}_attached"
done
unlock_cases="unlock_select_released unlock_blob_open unlock_blob_open_released
unlock_backup_source unlock_backup_source_released
unlock_fresh_table_exists unlock_fresh_table_exists_released"
# one at a time: what they print depends on how busy the machine is
alone="cpu_waits_lock cpu_waits_commit cpu_waits_line
threads_beside_readers_insert threads_beside_readers_begin_exclusive
threads_beside_readers_vacuum threads_beside_readers_backup_into
threads_beside_readers_restore_into threads_checkpoints
threads_autocommit_writes threads_autocommit_writes_wal
threads_short_beside_long threads_cost_of_turns"
times="time_script_plain time_script_trigger_in_name time_script_virtual_in_text
time_script_signs_in_text time_script_comments time_script_pragma_word"

# (many hanging cases must not end the part without results. The time counts
# from the end of the builds)
began=$SECONDS
late() {
  [ $((SECONDS - began)) -lt 840 ] && return 1
  echo "out of time: $1 did not run"
  broken=1
}

n=0
start() { # FUNCTION BUILD CASE : its line goes to a file of its own
  n=$((n + 1))
  "$1" "$2" "$3" >"$work/out/$(printf '%04d' $n)"
}
beside() { # BUILD CASES : four at a time
  local c kind=$1
  shift
  for c in "$@"; do
    late "$c" && continue
    n=$((n + 1))
    report "$kind" "$c" >"$work/out/$(printf '%04d' $n)" &
    while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  done
  wait
}

# shellcheck disable=SC2086
{
  beside plain $cases
  [ $sessions = no ] || beside session $session_cases
  beside unlock $unlock_cases
}
for c in $alone; do
  late "$c" || start report plain "$c"
done
for c in $times; do
  late "$c" || start timed plain "$c"
done
for f in "$work"/out/*; do
  # a case without its line: the harness failed there
  if [ -s "$f" ]; then cat "$f"; else echo "no line in $(basename "$f")" >&2; broken=1; fi
done | tee "$tsv"
if [ "$(wc -l <"$tsv")" -ne "$n" ]; then
  echo "$n cases ran, not all have a line"
  broken=1
fi
# the original must get through every case: otherwise the case is wrong
if awk -F'\t' '$3 ~ /exit=/ { print "the original did not finish the case " $2; bad = 1 } END { exit !bad }' "$tsv"; then
  broken=1
fi
exit $broken
