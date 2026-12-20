#!/usr/bin/env bash
# Download the full original SQLite source tree (with test/) into build/src/sqlite-src and print its path.
set -euo pipefail
cd "$(dirname "$0")/.."
. ci/versions.env
if [ ! -d build/src/sqlite-src/test ]; then
  mkdir -p build/src
  curl -fsSL --retry 3 -o build/src/sqlite-src.zip "https://sqlite.org/$SQLITE_YEAR/sqlite-src-$SQLITE_VERNUM.zip"
  rm -rf build/src/sqlite-src build/src/unz; unzip -q build/src/sqlite-src.zip -d build/src/unz
  mv build/src/unz/sqlite-src-* build/src/sqlite-src; rmdir build/src/unz
fi
echo "$PWD/build/src/sqlite-src"
