#!/usr/bin/env bash
# Differential probe over SQLite's own C API vs ox-sqlite's safe Library API:
# session rebaser, streaming changesets/patchsets/changegroups (*_strm),
# remaining session/changegroup/changeset APIs, preupdate_blobwrite/depth,
# WAL hooks/checkpoints, carray_bind_v2, snapshot, serialize/deserialize,
# error_offset, stmt_isexplain/busy/readonly, column metadata, and utilities.
#
# Writes $RESULTS_DIR/capi.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
#
# Exit 1 when the original does not get through a case or a build fails.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/capi.tsv"
: >"$tsv"

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib" "$work/run" "$work/out"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
cp -r "$here/orig" "$here/ox" "$work/"
echo "ox-sqlite = { path = \"$ox_crate\" }" >>"$work/ox/Cargo.toml"

SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
  RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" \
  CARGO_TARGET_DIR="$work/target-orig" \
  timeout -k 10 600 cargo build --release --manifest-path "$work/orig/Cargo.toml" &
b1=$!

CARGO_TARGET_DIR="$work/target-ox" \
  timeout -k 10 1200 cargo build --release --manifest-path "$work/ox/Cargo.toml"
wait "$b1"

orig_cases=$("$work/target-orig/release/capi-orig" --list)
ox_cases=$("$work/target-ox/release/capi-ox" --list)
if [ "$orig_cases" != "$ox_cases" ]; then
  echo "HARNESS FAILURE: case list mismatch between orig and ox" >&2
  diff -u <(printf '%s\n' "$orig_cases") <(printf '%s\n' "$ox_cases") || true
  exit 1
fi

run() { # ENGINE CASE TAG
  local dir="$work/run/$2-$3" out rc=0
  mkdir -p "$dir"
  (
    unset SQLITE_TMPDIR TMPDIR TZ
    umask 022
    exec timeout -k 5 60 "$work/target-$1/release/capi-$1" "$2" "$dir" >"$dir.out" 2>"$dir.err"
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

one() { # CASE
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
  elif [ "$o1" = "$x1" ]; then
    v=SAME
  else
    v=DIFF
  fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$1" "$o" "$x" >"$work/out/$1"
}

for c in $orig_cases; do
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  one "$c" &
done
wait

broken=0
for c in $orig_cases; do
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
