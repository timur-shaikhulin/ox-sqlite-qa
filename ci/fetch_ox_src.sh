#!/usr/bin/env bash
# Clone ox-sqlite at OX_SQLITE_REF into build/ox-src and print its path.
# Env: OX_SQLITE_REPO (owner/name, an Actions variable), OX_SQLITE_TOKEN (a secret; empty once the repository is public)
set -euo pipefail
cd "$(dirname "$0")/.."
. ci/versions.env
if [ -z "${OX_SQLITE_REPO:-}" ]; then
  echo "::error::The Actions variable OX_SQLITE_REPO is not set (owner/name of the ox-sqlite repository). See README, 'CI setup'." >&2
  exit 1
fi
if [ ! -d build/ox-src/.git ]; then
  mkdir -p build
  auth=()
  if [ -n "${OX_SQLITE_TOKEN:-}" ]; then
    basic=$(printf 'x-access-token:%s' "$OX_SQLITE_TOKEN" | base64 -w0)
    echo "::add-mask::$basic"
    auth=(-c "http.https://github.com/.extraheader=AUTHORIZATION: basic $basic")
  fi
  git "${auth[@]}" clone --quiet --depth 1 --branch "$OX_SQLITE_REF" "https://github.com/$OX_SQLITE_REPO" build/ox-src 2>/dev/null \
    || { git init -q build/ox-src && git -C build/ox-src "${auth[@]}" fetch --quiet --depth 1 "https://github.com/$OX_SQLITE_REPO" "$OX_SQLITE_REF" \
         && git -C build/ox-src checkout -q FETCH_HEAD; } \
    || { echo "::error::Cannot fetch $OX_SQLITE_REPO at $OX_SQLITE_REF. Check the variable OX_SQLITE_REPO and the secret OX_SQLITE_TOKEN." >&2; exit 1; }
fi
echo "$PWD/build/ox-src"
