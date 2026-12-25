#!/usr/bin/env bash
# ox-rusqlite against rusqlite 0.44.0 over the original SQLite:
# oxlift 0.2.29 chunked backup, lazy preupdate hook, OR FAIL / FK / commit_hook
# error retention, RowValues / step_row, blob & session & carray edge cases.
# Writes $RESULTS_DIR/rusqlite.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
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

export OX_SQLITE_REPO=${OX_SQLITE_REPO:-timur-shaikhulin/ox-sqlite}
oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib" "$work/include" "$work/run" "$work/out"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
export SQLITE3_LIB_DIR="$work/lib" SQLITE3_INCLUDE_DIR="$work/include" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1

main_features='"array", "backup", "blob", "collation", "column_decltype", "column_metadata", "functions", "hooks", "limits", "preupdate_hook", "serialize", "series", "session", "trace", "unlock_notify", "vtab", "wal"'

declare -A dep_main flags
dep_main[orig]="rusqlite = { version = \"=0.44.0\", features = [$main_features] }"
dep_main[ox]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [$main_features] }"
flags[orig]="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl"
flags[ox]=""

for e in orig ox; do
  cp -r "$here/probe" "$work/probe-$e"
  echo "${dep_main[$e]}" >>"$work/probe-$e/Cargo.toml"
done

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

build() { # ENGINE
  RUSTFLAGS="${flags[$1]}" CARGO_TARGET_DIR="$work/target-$1" \
    timeout -k 10 900 cargo build --release --bin vh6-rusqlite-probe --manifest-path "$work/probe-$1/Cargo.toml"
}

build orig &
b1=$!
build ox
wait "$b1"

run() { # ENGINE CASE TAG
  local dir="$work/run/$2-$3" out rc=0
  mkdir -p "$dir"
  (
    unset SQLITE_TMPDIR TMPDIR TZ
    umask 022
    exec timeout -k 5 120 "$work/target-$1/release/vh6-rusqlite-probe" "$2" "$dir" >"$dir.out" 2>"$dir.err"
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
  elif [ "$o1" = "$x1" ]; then v=SAME
  else v=DIFF
  fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$1" "$o" "$x" >"$work/out/$1"
}

main_cases=$("$work/target-orig/release/vh6-rusqlite-probe" --list)
ox_cases=$("$work/target-ox/release/vh6-rusqlite-probe" --list)
if [ "$main_cases" != "$ox_cases" ]; then
  echo "case list mismatch between orig and ox" >&2
  exit 1
fi

ran=()
for c in $main_cases; do
  if [ -n "${ONLY_RE:-}" ] && ! [[ "$c" =~ $ONLY_RE ]]; then continue; fi
  ran+=("$c")
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  one "$c" &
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
