#!/usr/bin/env bash
# Check 2a (sqllogictest):
#   1. Build dual-engine in-process Rust runner (slt-diff) linking both
#      build/orig/libsqlite3_orig.a and ox-sqlite safe Rust API.
#   2. Shallow-clone the upstream sqllogictest corpus (622 .test files:
#      select1..5, evidence/, index/, random/).
#   3. Run every file differentially on SQLite 3.55.0 vs ox-sqlite, checking
#      exact statement errors, raw cell types/values, slt formatted values/MD5,
#      end-of-file PRAGMA integrity_check, and cross-engine DB reads.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR/findings"
work=$(mktemp -d)
cleanup() {
  chmod -R u+rwX "$work" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

echo "=== Step 1: prepare ox-sqlite source and original static library ==="
oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"   # (after the fetch: OX_CRATE_DIR follows the checkout's layout)
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"

echo "=== Step 2: build dual-engine slt-diff runner ==="
cp -r "$here/runner" "$work/runner"
cat >>"$work/runner/Cargo.toml" <<EOF

[dependencies]
ox-sqlite = { path = "$ox_crate" }
EOF
QA_ORIG_LIB_DIR="$root/build/orig" \
  CARGO_TARGET_DIR="$work/target" \
  cargo build --release --manifest-path "$work/runner/Cargo.toml"
cp "$work/target/release/slt-diff" "$work/slt-diff"
chmod +x "$work/slt-diff"

echo "=== Step 3: fetch sqllogictest corpus (622 .test files) ==="
git clone --depth 1 https://github.com/gregrahn/sqllogictest.git "$work/sqllogictest" \
  || { rm -rf "$work/sqllogictest"; sleep 5; git clone --depth 1 https://github.com/gregrahn/sqllogictest.git "$work/sqllogictest"; }
echo "sqllogictest commit: $(git -C "$work/sqllogictest" rev-parse HEAD)"

echo "=== Step 4: run differential sqllogictest suite ==="
mkdir -p "$work/dbs"
timeout 10800 "$work/slt-diff" \
  --test-dir "$work/sqllogictest/test" \
  --work-dir "$work/dbs" \
  --results-dir "$RESULTS_DIR" \
  --time-budget-secs 9000
