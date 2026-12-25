#!/usr/bin/env bash
# ox-rusqlite against rusqlite 0.44.0 over the original SQLite: session/changeset
# streaming, pragmas, statement/row combinators, transactions/savepoints,
# db_config, limits, WAL, serialize/deserialize, blob, carray, series, backup,
# trace_v2, interrupt, and extra_check.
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

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib" "$work/include" "$work/run" "$work/out"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
export SQLITE3_LIB_DIR="$work/lib" SQLITE3_INCLUDE_DIR="$work/include" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1

main_features='"array", "backup", "blob", "collation", "column_decltype", "column_metadata", "extra_check", "functions", "hooks", "limits", "preupdate_hook", "serialize", "series", "session", "trace", "unlock_notify", "vtab", "wal"'
extra_features='"extra_check"'

declare -A dep_main dep_extra flags
dep_main[orig]="rusqlite = { version = \"=0.44.0\", features = [$main_features] }"
dep_main[ox]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [$main_features] }"
dep_extra[orig]="rusqlite = { version = \"=0.44.0\", features = [$extra_features] }"
dep_extra[ox]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [$extra_features] }"
flags[orig]="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl"
flags[ox]=""

for e in orig ox; do
  cp -r "$here/probe" "$work/probe-$e"
  echo "${dep_main[$e]}" >>"$work/probe-$e/Cargo.toml"

  mkdir -p "$work/extra-$e/src/bin"
  cat >"$work/extra-$e/Cargo.toml" <<EOF
[package]
name = "extra-probe"
version = "0.1.0"
edition = "2021"

[workspace]

[dependencies]
${dep_extra[$e]}
EOF
  cp "$here/probe/src/util.rs" "$work/extra-$e/src/util.rs"
  cp "$here/extra.rs" "$work/extra-$e/src/bin/extra.rs"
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

build() { # DIR-PREFIX ENGINE BIN
  RUSTFLAGS="${flags[$2]}" CARGO_TARGET_DIR="$work/target-$2" \
    timeout -k 10 900 cargo build --release --bin "$3" --manifest-path "$work/$1-$2/Cargo.toml"
}

build probe orig uncovered-rusqlite-probe &
b1=$!
build extra orig extra &
b2=$!
build probe ox uncovered-rusqlite-probe
build extra ox extra
wait "$b1" "$b2"

run() { # ENGINE BIN CASE TAG
  local dir="$work/run/$3-$4" out rc=0
  mkdir -p "$dir"
  (
    unset SQLITE_TMPDIR TMPDIR TZ
    umask 022
    exec timeout -k 5 90 "$work/target-$1/release/$2" "$3" "$dir" >"$dir.out" 2>"$dir.err"
  ) || rc=$?
  out=$(cat "$dir.out")
  [ "$rc" = 0 ] || out="exit=$rc $out $(grep -m1 -A1 'panicked at' "$dir.err" | tail -n 1 || true)"
  if [ -s "$dir.err" ]; then
    head -c 1500 "$dir.err" | sed "s/^/$3 $4: /" >&2
  fi
  out=${out//"$dir"/DIR}
  rm -rf "$dir"
  printf '%s' "$out" | tr '\t\n' '  '
}

one() { # BIN CASE
  local v o x o1 o2 x1 x2
  o1=$(run orig "$1" "$2" o1)
  x1=$(run ox "$1" "$2" x1)
  o2=$(run orig "$1" "$2" o2)
  x2=$(run ox "$1" "$2" x2)
  o=$o1 x=$x1
  if [ "$o1" != "$o2" ] || [ "$x1" != "$x2" ]; then
    v=FLAKY
    [ "$o1" = "$o2" ] || o="$o1 || $o2"
    [ "$x1" = "$x2" ] || x="$x1 || $x2"
  elif [ "$o1" = "$x1" ]; then v=SAME
  else v=DIFF
  fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$2" "$o" "$x" >"$work/out/$2"
}

main_cases=$("$work/target-orig/release/uncovered-rusqlite-probe" --list)
ox_cases=$("$work/target-ox/release/uncovered-rusqlite-probe" --list)
if [ "$main_cases" != "$ox_cases" ]; then
  echo "case list mismatch between orig and ox" >&2
  exit 1
fi
extra_cases="extra_pragma_uppercase_and_missing extra_returning_and_dml_counts"

for c in $main_cases; do
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  one uncovered-rusqlite-probe "$c" &
done
for c in $extra_cases; do
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  one extra "$c" &
done
wait

broken=0
for c in $main_cases $extra_cases; do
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
