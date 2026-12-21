#!/usr/bin/env bash
# Build the shared ci/qa-shell driver against ox-sqlite's safe Rust API.
# Usage: build_ox.sh [OX_SOURCE_DIR] [OUT_DIR]     defaults: build/ox-src (fetched), build/ox
# Uses the same CLI driver as build_orig.sh, so only the database engine differs.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
. ci/versions.env
[ -x build/orig/sqlite3 ] || ci/build_orig.sh >/dev/null
oxsrc=${1:-$(ci/fetch_ox_src.sh)}
out=${2:-build/ox}
mkdir -p "$out"
oxsrc_abs=$(realpath "$oxsrc")
default_oxsrc_abs=$(realpath -m "$root/build/ox-src")
out_abs=$(realpath -m "$out")
default_out_abs=$(realpath -m "$root/build/ox")
commit=$(git -C "$oxsrc_abs" rev-parse HEAD 2>/dev/null || echo custom)
printf '%s\n' "$commit" > "$out/COMMIT"
ox_crate=$(realpath "$oxsrc_abs/$OX_CRATE_DIR")
if [ ! -f "$ox_crate/Cargo.toml" ]; then
  echo "::error::No Cargo.toml at '$ox_crate'. Fix OX_CRATE_DIR in ci/versions.env (PLAN.md, check 0)." >&2
  exit 1
fi

ox_stamp=$({
  printf '%s\n' "$commit" "${RUSTFLAGS:-}" "${CARGO_ENCODED_RUSTFLAGS:-}" \
    "${CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS:-}" "${CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS:-}"
  rustc -V
  cat ci/versions.env ci/qa-shell/Cargo.toml ci/qa-shell/build.rs ci/qa-shell/src/main.rs
} | sha256sum | awk '{print $1}')

is_default=0
if [ "$oxsrc_abs" = "$default_oxsrc_abs" ] && [ "$out_abs" = "$default_out_abs" ]; then
  is_default=1
fi

if [ "$is_default" = 1 ] && [ -x "$out/sqlite3" ] && [ "$(cat "$out/.stamp" 2>/dev/null || true)" = "$ox_stamp" ]; then
  echo "Using cached build/ox/sqlite3 ($commit)"
else
  src_copy="$out/.qa-shell-src"
  rm -rf "$src_copy"
  cp -r ci/qa-shell "$src_copy"
  cat >>"$src_copy/Cargo.toml" <<EOF

[dependencies]
ox-sqlite = { path = "$ox_crate" }
EOF
  CARGO_TARGET_DIR="$root/build/qa-shell-ox-target" \
    cargo build --release --manifest-path "$src_copy/Cargo.toml" --features ox
  cp "$root/build/qa-shell-ox-target/release/qa-shell" "$out/sqlite3"
  rm -rf "$src_copy"
  if [ "$is_default" = 1 ]; then
    printf '%s\n' "$ox_stamp" > "$out/.stamp"
  fi
fi

"$out/sqlite3" :memory: "select 'ox-sqlite', sqlite_version(), sqlite_source_id();"
a=$("$root/build/orig/sqlite3" :memory: "select sqlite_source_id();")
b=$("$out/sqlite3" :memory: "select sqlite_source_id();")
if [ "$a" != "$b" ]; then
  echo "::error::Version mismatch: original '$a', ox-sqlite '$b'. Set SQLITE_VERNUM in ci/versions.env to the version ox-sqlite was translated from." >&2
  exit 1
fi
