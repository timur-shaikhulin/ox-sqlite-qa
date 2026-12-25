#!/usr/bin/env bash
# The API for functions of one's own in FTS5 (Fts5ExtensionApi): ox/ through
# ox-sqlite's methods, orig/ through SQLite's C API (the declarations are those
# of libsqlite3-sys). Both print one line per case, "CASE<TAB>ANSWER".
# Writes $RESULTS_DIR/fts5.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
# Exit 1 when the original does not get through a case, or a build fails.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/fts5.tsv"
: >"$tsv"

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
cp -r "$here/orig" "$here/ox" "$work/"
echo "ox-sqlite = { path = \"$ox_crate\" }" >>"$work/ox/Cargo.toml"
SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
  RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" CARGO_TARGET_DIR="$work/target-orig" \
  timeout -k 10 400 cargo build --release --manifest-path "$work/orig/Cargo.toml"
CARGO_TARGET_DIR="$work/target-ox" timeout -k 10 900 cargo build --release --manifest-path "$work/ox/Cargo.toml"

for e in orig ox; do
  for i in 1 2; do
    timeout -k 5 90 "$work/target-$e/release/fts5-$e" >"$work/$e$i" || echo "$e, run $i: exit $?"
  done
done
answer() { awk -F'\t' -v c="$2" '$1 == c { print $2 }' "$work/$1"; }
broken=0
for c in control_builtin_functions phrase_next phrase_next_column_detail_full phrase_next_column_detail_column \
  auxdata_library_memory auxdata_read_back auxdata_freed_with_clear_0 auxdata_freed_with_clear_1; do
  o=$(answer orig1 "$c") x=$(answer ox1 "$c")
  if [ "$o" != "$(answer orig2 "$c")" ] || [ "$x" != "$(answer ox2 "$c")" ]; then v=FLAKY
  elif [ "$o" = "$x" ]; then v=SAME
  else v=DIFF
  fi
  [ -n "$o" ] || { echo "the original did not finish the case $c"; broken=1; }
  printf '%s\t%s\t%s\t%s\n' "$v" "$c" "$o" "${x:-no answer}" | tee -a "$tsv"
done
exit $broken
