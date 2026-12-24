#!/usr/bin/env bash
# probe.sh FILE.rs FEATURES [DEPENDENCIES]: builds the program FILE.rs with
# rusqlite 0.43.0 over the original SQLite 3.55.0 and with ox-rusqlite (under
# the name rusqlite), runs each twice in a new folder and compares what they
# print. FEATURES: rusqlite's, with commas. DEPENDENCIES: lines for Cargo.toml.
# A program that does not compile prints the compiler's errors instead.
# Exit 0: the same. 1: different, or something is broken.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
oxsrc=$(cd "$root" && ci/fetch_ox_src.sh)
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh" >&2
mkdir "$work/lib"; cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
features=$(sed -E 's/ //g; s/[^,]+/"&"/g' <<<"$2")
for e in orig ox; do
  mkdir -p "$work/$e/src" "$work/run-$e"
  cp "$here/$1" "$work/$e/src/main.rs"
  case $e in
    orig) crate='version = "=0.43.0"' ;;
    ox) crate="package = \"ox-rusqlite\", path = \"$ox_rusqlite\"" ;;
  esac
  printf '[package]\nname = "probe"\nversion = "0.1.0"\nedition = "2021"\n[workspace]\n[dependencies]\nrusqlite = { %s, features = [%s] }\n%s\n' \
    "$crate" "$features" "${3:-}" >"$work/$e/Cargo.toml"
  if SQLITE3_LIB_DIR="$work/lib" SQLITE3_INCLUDE_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
    RUSTFLAGS="-C link-arg=-lm" CARGO_TARGET_DIR="$work/target-$e" \
    cargo build -q --release --manifest-path "$work/$e/Cargo.toml" >"$work/build-$e.log" 2>&1; then
    for n in 1 2; do
      rm -rf "$work/run-$e"; mkdir "$work/run-$e"
      rc=0
      ( cd "$work/run-$e" && timeout -k 5 120 "$work/target-$e/release/probe" ) >"$work/$e.$n" 2>&1 || rc=$?
      echo "exit $rc" >>"$work/$e.$n"
    done
    if ! cmp -s "$work/$e.1" "$work/$e.2"; then echo "not steady with $e:"; diff "$work/$e.1" "$work/$e.2" || true; exit 1; fi
  else
    { echo "does not compile:"; grep -E '^error(\[E[0-9]+\])?:' "$work/build-$e.log" | grep -v 'could not compile' | sort -u || true; } >"$work/$e.1"
    cat "$work/build-$e.log" >&2
    if [ $e = orig ]; then echo "broken: it must compile with rusqlite"; exit 1; fi
  fi
done
echo "== original"; cat "$work/orig.1"
echo "== ox-sqlite"; cat "$work/ox.1"
if cmp -s "$work/orig.1" "$work/ox.1"; then echo "SAME"; else echo "DIFF"; exit 1; fi
