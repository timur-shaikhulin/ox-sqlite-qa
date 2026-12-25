#!/usr/bin/env bash
# ox-rusqlite against rusqlite 0.44.0 over the original SQLite: which names are
# the same database in memory, reached by opening it, by ATTACH and by both.
# Writes $RESULTS_DIR/rusqlite.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
#
# probe/ is one program over both. Each case runs in its own process and
# directory, twice on each engine. A case is WAY_NAMES. The ways: `open`, both
# connections open it; `attach`, both attach it, to databases of their own;
# `beside`, both attach it to the same database; `opened`, the first opens it and
# the second attaches it; `attached`, the other way round. For each pair of
# names: what the second connection sees, what the first sees of the second's
# writing, and what is left when the first is closed.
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
mkdir -p "$work/lib" "$work/run" "$work/out"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
export SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1

declare -A dep flags
dep[orig]='rusqlite = { version = "=0.44.0" }'
dep[ox]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\" }"
flags[orig]="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl"
flags[ox]=""
for e in orig ox; do
  cp -r "$here/probe" "$work/probe-$e"
  echo "${dep[$e]}" >>"$work/probe-$e/Cargo.toml"
done
build() { # PROGRAM ENGINE
  RUSTFLAGS="${flags[$2]}" CARGO_TARGET_DIR="$work/target-$2" \
    timeout -k 10 900 cargo build --release --manifest-path "$work/$1-$2/Cargo.toml"
}
build probe orig &
one_build=$!
build probe ox
wait "$one_build"

run() { # ENGINE CASE TAG [SEED]
  local dir="$work/run/$2-$3" out rc=0
  mkdir -p "$dir"
  # (output to a file: a process that hangs after the case would keep a pipe open)
  (
    unset SQLITE_TMPDIR TMPDIR TZ
    umask 022
    exec timeout -k 5 280 "$work/target-$1/release/shared-memory-probe" "$2" "$dir" ${4:-} >"$dir.out" 2>"$dir.err"
  ) || rc=$?
  out=$(cat "$dir.out")
  [ "$rc" = 0 ] || out="exit=$rc $out"
  if [ -s "$dir.err" ]; then
    head -c 3000 "$dir.err" | sed "s/^/$2 $3: /" >&2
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

cases="control_version open_flags"
for way in open attach beside opened attached; do
  for names in same order vfs othervfs spelled private file; do
    cases="$cases ${way}_$names"
  done
done
for c in $cases; do
  one "$c"
done

broken=0
for c in $cases; do
  if [ ! -s "$work/out/$c" ]; then
    echo "no result of the case $c"
    broken=1
    continue
  fi
  tee -a "$tsv" <"$work/out/$c"
  case $(cut -f3 "$work/out/$c") in
    *exit=* | *panic*)
      echo "the original did not finish the case $c"
      broken=1
      ;;
  esac
done
exit $broken
