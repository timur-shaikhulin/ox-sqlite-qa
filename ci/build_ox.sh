#!/usr/bin/env bash
# Build the sqlite3 shell linked with ox-sqlite.
# Usage: build_ox.sh [OX_SOURCE_DIR] [OUT_DIR]     defaults: build/ox-src (fetched), build/ox
# The same shell.c as the original is used, so only the library differs.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
. ci/versions.env
[ -f build/src/amalgamation/shell.c ] || ci/build_orig.sh >/dev/null
oxsrc=${1:-$(ci/fetch_ox_src.sh)}
out=${2:-build/ox}
mkdir -p "$out"
( cd "$oxsrc" && eval "$OX_BUILD_CMD" )
# shellcheck disable=SC2086
lib=$(cd "$oxsrc" && ls $OX_STATICLIB_GLOB 2>/dev/null | head -n 1 || true)
if [ -z "$lib" ]; then
  echo "::error::No library matches OX_STATICLIB_GLOB='$OX_STATICLIB_GLOB' after '$OX_BUILD_CMD'. Fix ci/versions.env (PLAN.md, check 0)." >&2
  exit 1
fi
flags=$(grep -v '^#' ci/sqlite-flags.txt | xargs)
# shellcheck disable=SC2086
gcc -O2 $flags -I build/src/amalgamation build/src/amalgamation/shell.c "$oxsrc/$lib" $OX_LINK_LIBS -o "$out/sqlite3"
git -C "$oxsrc" rev-parse HEAD >"$out/COMMIT" 2>/dev/null || true
"$out/sqlite3" :memory: "select 'ox-sqlite', sqlite_version(), sqlite_source_id();"
a=$("$root/build/orig/sqlite3" :memory: "select sqlite_source_id();")
b=$("$out/sqlite3" :memory: "select sqlite_source_id();")
if [ "$a" != "$b" ]; then
  echo "::error::Version mismatch: original '$a', ox-sqlite '$b'. Set SQLITE_VERNUM in ci/versions.env to the version ox-sqlite was translated from." >&2
  exit 1
fi
