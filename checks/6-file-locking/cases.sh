#!/usr/bin/env bash
# cases.sh OUT CASE...: builds the probe with rusqlite 0.43.0 over the original
# SQLite, with ox-rusqlite and with ox-rusqlite's feature byte_range_locks, and
# runs each case twice with the first two. Adds a line to OUT for each:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
# Exit 1: something is not as the check needs it, nothing is said about ox-sqlite.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
: "${ORIG_SQLITE3:?}"
tsv=$1; shift
work=$(mktemp -d -p /tmp)
fat=""
trap '[ -z "$fat" ] || sudo -n umount "$fat"; rm -rf "$work"' EXIT
chmod 755 "$work"
# ("File issue" gives the source repository to its build step only)
export OX_SQLITE_REPO=${OX_SQLITE_REPO:-timur-shaikhulin/ox-sqlite}
oxsrc=$(cd "$root" && ci/fetch_ox_src.sh)
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh" >&2
mkdir "$work/lib"; cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
build() { # ENGINE DEPENDENCY
  cp -r "$here/probe" "$work/$1"
  echo "rusqlite = { $2 }" >>"$work/$1/Cargo.toml"
  SQLITE3_LIB_DIR="$work/lib" SQLITE3_INCLUDE_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
    RUSTFLAGS="-C link-arg=-lm" CARGO_TARGET_DIR="$work/target-$1" \
    cargo build -q --release --manifest-path "$work/$1/Cargo.toml" || { echo "does not build: $1"; exit 1; }
}
build orig 'version = "=0.43.0"'
build ox "package = \"ox-rusqlite\", path = \"$ox_rusqlite\""
build locks "package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [\"byte_range_locks\"]"

run() { # ENGINE CASE N: prints what the case says
  local dir="$work/run/$1-$2-$3" rc=0 other=$1
  mkdir -p "$dir"; chmod 755 "$work/run" "$dir"
  [ "$1" = orig ] || other=locks
  if [ "$2" = fat-volume ]; then
    truncate -s 64M "$work/fat.img"; mkfs.vfat "$work/fat.img" >/dev/null
    mkdir -p "$work/fat"; sudo -n mount -o "loop,uid=$(id -u)" "$work/fat.img" "$work/fat"; fat="$work/fat"
  fi
  ( cd "$dir" && FAT="$work/fat" OTHER_BUILD="$work/target-$other/release/locking-probe" \
      timeout -k 5 300 "$work/target-$1/release/locking-probe" "$2" ) >"$dir.out" 2>"$dir.err" || rc=$?
  if [ -n "$fat" ]; then sudo -n umount "$fat"; fat=""; rm "$work/fat.img"; fi
  { cat "$dir.out"; [ $rc = 0 ] || { echo "exit $rc"; grep -v ^NOTE "$dir.err" | head -5; }; } | tr '\t' ' '
  sed "s/^NOTE/NOTE $2 $1/" "$dir.err" >&2
  [ "$1" != orig ] || [ $rc = 0 ]
}
for c in "$@"; do
  for e in orig ox; do for n in 1 2; do
    run $e "$c" $n >"$work/$e.$n" || { echo "the original does not get through $c:"; cat "$work/$e.$n"; exit 1; }
  done; done
  verdict=DIFF
  if ! cmp -s "$work/orig.1" "$work/orig.2" || ! cmp -s "$work/ox.1" "$work/ox.2"; then verdict=FLAKY
  elif cmp -s "$work/orig.1" "$work/ox.1"; then verdict=SAME; fi
  echo "== $c: $verdict"
  for e in orig ox; do
    echo "-- $e"; cat "$work/$e.1"
    cmp -s "$work/$e.1" "$work/$e.2" || { echo "-- $e, second run"; cat "$work/$e.2"; }
  done
  one() { paste -sd '|' "$1" | sed 's/|/ | /g'; }
  printf '%s\t%s\t%s\t%s\n' $verdict "$c" "$(one "$work/orig.1")" "$(one "$work/ox.1")" >>"$tsv"
done
