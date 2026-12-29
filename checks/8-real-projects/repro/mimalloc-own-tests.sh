#!/usr/bin/env bash
# ox-rusqlite's own tests with the system's allocator and with mimalloc 0.1.52 as the global one.
# Exit 0: each test has the same result. 1: some differ.
set -euo pipefail
root=$(cd "$(dirname "$0")/../../.." && pwd)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
oxsrc=$(cd "$root" && ci/fetch_ox_src.sh)
. "$root/ci/versions.env"
for a in system mimalloc; do
  cp -r "$oxsrc/$(dirname "$OX_CRATE_DIR")" "$work/$a"
  d=$work/$a/ox-rusqlite
  if [ $a = mimalloc ]; then
    printf '\n[dev-dependencies]\nmimalloc = "=0.1.52"\nlibmimalloc-sys = "=0.1.49"\n' >>"$d/Cargo.toml"
    for t in "$d"/tests/*.rs; do
      grep -q global_allocator "$t" || printf '\n#[global_allocator]\nstatic QA_MIMALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;\n' >>"$t"
    done
  fi
  rc=0
  CARGO_TARGET_DIR="$work/target" cargo test --no-fail-fast --manifest-path "$d/Cargo.toml" --features bundled-full,session,preupdate_hook --tests >"$work/$a.log" 2>&1 || rc=$?
  sed -nE 's#^ +Running tests/([a-z0-9_]+)\.rs.*#\#\1#p; s/^test (.*) \.\.\. (ok|FAILED|ignored).*/\1\t\2/p' "$work/$a.log" |
    awk '/^#/ {f = substr($0, 2); next} {print f "::" $0}' | sort >"$work/$a.tsv"
  echo "== $a: exit $rc, $(cut -f2 "$work/$a.tsv" | sort | uniq -c | tr -s ' \n' ' ')"
  if ! grep -q $'\tok$' "$work/$a.tsv"; then echo "broken: no test ran"; tail -n 40 "$work/$a.log"; exit 2; fi
done
if diff "$work/system.tsv" "$work/mimalloc.tsv"; then echo SAME; else
  echo "== failures with mimalloc"; grep -A12 -E '^---- .* stdout ----' "$work/mimalloc.log" | cut -c1-300 | head -n 150
  echo DIFF; exit 1
fi
