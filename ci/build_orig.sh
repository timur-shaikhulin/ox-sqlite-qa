#!/usr/bin/env bash
# Build the original sqlite3 driver (shared ci/qa-shell linked with SQLite C) into build/orig/sqlite3.
# With the argument "san", also build build/orig-san/sqlite3 with shell.c, ASan and UBSan.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
. ci/versions.env
flags=$(grep -v '^#' ci/sqlite-flags.txt | xargs)
src=build/src/amalgamation
ensure_src() {
  if [ ! -f "$src/sqlite3.c" ] || [ ! -f "$src/shell.c" ]; then
    mkdir -p build/src
    curl -fsSL --retry 3 -o build/src/amalgamation.zip \
      "https://sqlite.org/$SQLITE_YEAR/sqlite-amalgamation-$SQLITE_VERNUM.zip"
    rm -rf "$src"; unzip -q -o -j build/src/amalgamation.zip -d "$src"
  fi
}

lib_stamp=$({ gcc --version | head -n 1; echo "$SQLITE_YEAR $SQLITE_VERNUM"; cat ci/versions.env ci/sqlite-flags.txt; } | sha256sum | awk '{print $1}')
mkdir -p build/orig
if [ -f build/orig/libsqlite3_orig.a ] && [ "$(cat build/orig/.lib.stamp 2>/dev/null || true)" = "$lib_stamp" ]; then
  echo "Using cached build/orig/libsqlite3_orig.a"
else
  ensure_src
  # shellcheck disable=SC2086
  gcc -O2 $flags -c "$src/sqlite3.c" -o build/orig/sqlite3.o
  ar rcs build/orig/libsqlite3_orig.a build/orig/sqlite3.o
  rm -f build/orig/sqlite3.o
  printf '%s\n' "$lib_stamp" > build/orig/.lib.stamp
fi

runner_stamp=$({
  printf '%s\n' "$lib_stamp" "${RUSTFLAGS:-}" "${CARGO_ENCODED_RUSTFLAGS:-}"
  rustc -V
  cat ci/qa-shell/Cargo.toml ci/qa-shell/build.rs ci/qa-shell/src/main.rs
} | sha256sum | awk '{print $1}')
if [ -x build/orig/sqlite3 ] && [ "$(cat build/orig/.stamp 2>/dev/null || true)" = "$runner_stamp" ]; then
  echo "Using cached build/orig/sqlite3"
else
  QA_ORIG_LIB_DIR="$root/build/orig" CARGO_TARGET_DIR="$root/build/qa-shell-orig-target" \
    cargo build --release --manifest-path ci/qa-shell/Cargo.toml --features orig
  cp "$root/build/qa-shell-orig-target/release/qa-shell" build/orig/sqlite3
  printf '%s\n' "$runner_stamp" > build/orig/.stamp
fi
build/orig/sqlite3 :memory: "select 'original', sqlite_version(), sqlite_source_id();"

if [ "${1:-}" = san ]; then
  mkdir -p build/orig-san
  if [ -x build/orig-san/sqlite3 ] && [ "$(cat build/orig-san/.stamp 2>/dev/null || true)" = "$lib_stamp" ]; then
    echo "Using cached build/orig-san/sqlite3"
  else
    ensure_src
    # shellcheck disable=SC2086
    gcc -O1 -g -fsanitize=address,undefined -fno-omit-frame-pointer $flags \
      "$src/shell.c" "$src/sqlite3.c" -lpthread -ldl -lm -o build/orig-san/sqlite3
    printf '%s\n' "$lib_stamp" > build/orig-san/.stamp
  fi
fi
