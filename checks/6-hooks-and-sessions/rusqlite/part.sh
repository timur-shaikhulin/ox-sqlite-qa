#!/usr/bin/env bash
# ox-rusqlite against rusqlite 0.44.0 over the original SQLite: what hooks are
# told, what sessions record and apply, and what a hook and a call of an open
# blob cost.
# Writes $RESULTS_DIR/rusqlite.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
#
# probe/ is one program over both. Each case runs in its own process and
# directory, twice on each engine; a time is the least of five processes.
#
# Exit 1 when the original does not get through a case: the case is wrong then,
# whatever its verdict.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/rusqlite.tsv"
: >"$tsv"

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib" "$work/include" "$work/run" "$work/out"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
export SQLITE3_LIB_DIR="$work/lib" SQLITE3_INCLUDE_DIR="$work/include" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1

declare -A dep flags
dep[orig]='rusqlite = { version = "=0.44.0", features = ["blob", "hooks", "preupdate_hook", "session", "trace"] }'
dep[ox]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [\"blob\", \"hooks\", \"preupdate_hook\", \"session\", \"trace\"] }"
flags[orig]="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl"
flags[ox]=""
for e in orig ox; do
  cp -r "$here/probe" "$work/probe-$e"
  echo "${dep[$e]}" >>"$work/probe-$e/Cargo.toml"
done
# The original's features session and preupdate_hook read SQLite's header: the
# one that libsqlite3-sys carries is of the same version as the library.
cargo fetch --manifest-path "$work/probe-orig/Cargo.toml"
header=$(find "${CARGO_HOME:-$HOME/.cargo}/registry/src" \
  -path '*/libsqlite3-sys-0.41.0/sqlite3/sqlite3.h' | head -n 1)
cp "$header" "$work/include/"
if ! ldconfig -p | grep -q libclang && ! ls /usr/lib/llvm-*/lib/libclang*.so* >/dev/null 2>&1; then
  sudo=""
  [ "$(id -u)" = 0 ] || sudo="sudo -n"
  $sudo apt-get update -qq || true
  $sudo apt-get install -y -qq libclang-dev || echo "libclang was not installed"
fi
build() { # PROGRAM ENGINE
  RUSTFLAGS="${flags[$2]}" CARGO_TARGET_DIR="$work/target-$2" \
    timeout -k 10 900 cargo build --release --manifest-path "$work/$1-$2/Cargo.toml"
}
build probe orig &
one_build=$!
build probe ox
wait "$one_build"

run() { # ENGINE CASE TAG
  local dir="$work/run/$2-$3" out rc=0
  mkdir -p "$dir"
  # (output to a file: a process that hangs after the case would keep a pipe open)
  (
    unset SQLITE_TMPDIR TMPDIR TZ
    umask 022
    exec timeout -k 5 90 "$work/target-$1/release/hooks-probe" "$2" "$dir" >"$dir.out" 2>"$dir.err"
  ) || rc=$?
  out=$(cat "$dir.out")
  [ "$rc" = 0 ] || out="exit=$rc $out"
  if [ -s "$dir.err" ]; then
    head -c 1500 "$dir.err" | sed "s/^/$2 $3: /" >&2
  fi
  out=${out//"$dir"/DIR}
  rm -rf "$dir"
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

cases="control_version
  preupdate_values preupdate_in_triggers hooks_in_order hook_removed progress_stops
  authorizer_denies trace_events
  session_records session_applies session_conflicts session_random
  session_without_changes_wal session_without_changes_journal
  session_of_a_dropped_table"
times="time_preupdate_update time_preupdate_insert time_preupdate_delete
  time_preupdate_update_all_values time_preupdate_insert_all_values
  time_preupdate_delete_all_values time_preupdate_update_large_unread
  time_update_hook time_commit_hook
  time_progress_every_1000 time_authorizer
  time_blob_reopen time_blob_reopen_read_only time_blob_read_8 time_blob_write_8
  time_blob_read_4096"
for c in $cases; do
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  one "$c" &
done
wait

# Milliseconds, the least of five runs in turns, when nothing else runs. A
# difference is more than three times of at least 50 ms.
for c in $times; do
  o=() x=()
  for i in 1 2 3 4 5; do
    o+=("$(run orig "$c" "o$i")")
    x+=("$(run ox "$c" "x$i")")
  done
  echo "TIME $c: original ${o[*]} ms, ox-sqlite ${x[*]} ms"
  a=$(printf '%s\n' "${o[@]}" | sort -n | head -n 1)
  b=$(printf '%s\n' "${x[@]}" | sort -n | head -n 1)
  v=SAME
  if ! [[ $a =~ ^[0-9]+$ ]]; then a="exit=1 $a"
  elif ! [[ $b =~ ^[0-9]+$ ]]; then v=DIFF
  elif [ "$a" -ge 50 ] && [ "$b" -gt $((a * 3)) ]; then v=DIFF
  fi
  printf '%s\t%s\t%s ms\t%s ms\n' "$v" "$c" "$a" "$b" >"$work/out/$c"
done

broken=0
for c in $cases $times; do
  if [ ! -s "$work/out/$c" ]; then
    echo "no result of the case $c"
    broken=1
    continue
  fi
  tee -a "$tsv" <"$work/out/$c"
  case $(cut -f3 "$work/out/$c") in
    *exit=* | *"no answer"* | *"setup "* | *"setup:"* | *panic*)
      echo "the original did not finish the case $c"
      broken=1
      ;;
  esac
done
exit $broken
