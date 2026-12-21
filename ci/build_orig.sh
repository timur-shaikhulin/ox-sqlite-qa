#!/usr/bin/env bash
# Build the original sqlite3 driver (shared ci/qa-shell linked with SQLite C) into build/orig/sqlite3.
# With the argument "san", also build build/orig-san/sqlite3 with shell.c, ASan and UBSan.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
. ci/versions.env
flags=$(grep -v '^#' ci/sqlite-flags.txt | xargs)
src=build/src/amalgamation
if [ ! -f "$src/sqlite3.c" ]; then
  mkdir -p build/src
  curl -fsSL --retry 3 -o build/src/amalgamation.zip \
    "https://sqlite.org/$SQLITE_YEAR/sqlite-amalgamation-$SQLITE_VERNUM.zip"
  rm -rf "$src"; unzip -q -o -j build/src/amalgamation.zip -d "$src"
fi
mkdir -p build/orig
# shellcheck disable=SC2086
gcc -O2 $flags -c "$src/sqlite3.c" -o build/orig/sqlite3.o
ar rcs build/orig/libsqlite3_orig.a build/orig/sqlite3.o
QA_ORIG_LIB_DIR="$root/build/orig" CARGO_TARGET_DIR="$root/build/qa-shell-orig-target" \
  cargo build --release --manifest-path ci/qa-shell/Cargo.toml --features orig
cp "$root/build/qa-shell-orig-target/release/qa-shell" build/orig/sqlite3
build/orig/sqlite3 :memory: "select 'original', sqlite_version(), sqlite_source_id();"
if [ "${1:-}" = san ]; then
  mkdir -p build/orig-san
  # shellcheck disable=SC2086
  gcc -O1 -g -fsanitize=address,undefined -fno-omit-frame-pointer $flags \
    "$src/shell.c" "$src/sqlite3.c" -lpthread -ldl -lm -o build/orig-san/sqlite3
fi
