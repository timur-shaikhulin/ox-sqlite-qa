#!/usr/bin/env bash
# ox-rusqlite's own tests with the system's allocator and with mimalloc 0.1.52 as the global one.
# In a release build: in a debug build one of its tests of backups beside a writer does not end, with either
# allocator, and SQLite's own backup would not either (the comments of pull request #76). Each test program
# has LIMIT seconds; one that needs more is named with its tests that had not ended.
# Exit 0: each test has the same result. 1: some differ. 2: a program did not build or did not end.
set -euo pipefail
root=$(cd "$(dirname "$0")/../../.." && pwd)
limit=${LIMIT:-300}
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
oxsrc=$(cd "$root" && ci/fetch_ox_src.sh)
. "$root/ci/versions.env"
broken=0
for a in system mimalloc; do
  cp -r "$oxsrc/$(dirname "$OX_CRATE_DIR")" "$work/$a"
  d=$work/$a/ox-rusqlite
  if [ $a = mimalloc ]; then
    printf '\n[dev-dependencies]\nmimalloc = "=0.1.52"\nlibmimalloc-sys = "=0.1.49"\n' >>"$d/Cargo.toml"
    for t in "$d"/tests/*.rs; do
      grep -q global_allocator "$t" || printf '\n#[global_allocator]\nstatic QA_MIMALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;\n' >>"$t"
    done
  fi
  cargo=(cargo test --manifest-path "$d/Cargo.toml" --features bundled-full,session,preupdate_hook --release)
  export CARGO_TARGET_DIR="$work/target-$a"
  echo "== $a: building"; SECONDS=0
  "${cargo[@]}" --tests --no-run >"$work/build.log" 2>&1 || { tail -n 40 "$work/build.log"; exit 2; }
  echo "built in $SECONDS s"
  : >"$work/$a.tsv"
  for t in "$d"/tests/*.rs; do
    n=$(basename "$t" .rs); rc=0; SECONDS=0
    timeout -k 10 "$limit" "${cargo[@]}" --test "$n" --no-fail-fast >"$work/$n.log" 2>&1 || rc=$?
    echo "$a $n: exit $rc, $SECONDS s"
    # (what a test prints can stand between its name and its result)
    sed -nE 's/^test (.*) \.\.\. (ok|FAILED|ignored).*/\1\t\2/p' "$work/$n.log" | sed "s/^/$n::/" >>"$work/$a.tsv"
    if [ $rc = 124 ] || [ $rc = 137 ]; then
      broken=2; echo "  did not end in $limit s:"; grep -E 'has been running|^running' "$work/$n.log" | sed 's/^/  /' || true
      echo "  ended:"; sed -nE 's/^test (.*) \.\.\. .*/    \1/p' "$work/$n.log"
      pkill -KILL -f "$CARGO_TARGET_DIR/" || true
    elif [ $rc != 0 ]; then
      grep -A12 -E '^---- .* stdout ----|^error|signal' "$work/$n.log" | cut -c1-300 | head -n 60 || true
    fi
  done
  sort -o "$work/$a.tsv" "$work/$a.tsv"
  echo "== $a: $(cut -f2 "$work/$a.tsv" | sort | uniq -c | tr -s ' \n' ' ')"
  grep -q $'\tok$' "$work/$a.tsv" || { echo "broken: no test ran"; exit 2; }
done
if diff "$work/system.tsv" "$work/mimalloc.tsv"; then echo SAME; else echo DIFF; [ $broken != 0 ] || broken=1; fi
exit $broken
