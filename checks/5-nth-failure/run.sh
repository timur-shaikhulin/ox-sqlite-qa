#!/usr/bin/env bash
# The Nth allocation, read, write, sync and truncate fails, for each N (see README.md).
# Exit 0: no damaged file, no lost commit, no panic, and the self-test found each planted fault.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
: "${RESULTS_DIR:?}" "${SHARD:?}"
mkdir -p "$RESULTS_DIR"
work=$(mktemp -d)
base=$(mktemp -d /dev/shm/nth.XXXXXX) || exit 1
trap 'rm -rf "$work" "$base"' EXIT

line=$(grep "^$SHARD " "$here/plan.txt") || { echo "no line for $SHARD in plan.txt"; exit 1; }
read -r _ kinds scenarios <<<"$line"

oxsrc=$("$root/ci/fetch_ox_src.sh") || exit 1
. "$root/ci/versions.env"
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh" || exit 1
features=
case $kinds in alloc) features=patched plants= ;; selftest) features=patched,planted plants=plants ;; esac
if [ -n "$features" ]; then
  bash "$here/patch_ox.sh" "$oxsrc" "$work/ox" "$plants" || exit 1
  oxsrc=$work/ox
fi
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR") || exit 1

cp -r "$here/probe" "$work/probe"
printf '\n[dependencies]\nox-sqlite = { path = "%s" }\n' "$ox_crate" >>"$work/probe/Cargo.toml"
gcc -O2 -Wall -Wextra -c "$here/probe/shim.c" -o "$work/shim.o" && ar rcs "$work/libnthshim.a" "$work/shim.o" || exit 1
QA_ORIG_LIB_DIR="$root/build/orig" QA_SHIM_DIR="$work" CARGO_TARGET_DIR="$work/target" \
  cargo build --release --features "$features" --manifest-path "$work/probe/Cargo.toml" || exit 1
nth=$work/target/release/nth

ulimit -c 0
fail=0
if [ "$kinds" = selftest ]; then
  "$nth" selftest "$base" || fail=1
  # every scenario in every journal mode is in the plan, once for the files and once for the memory
  for k in alloc read,write,full,sync,truncate; do
    while read -r n; do
      c=$(awk -v k="$k" '$2==k{print $3}' "$here/plan.txt" | tr , '\n' | grep -cxF -e "$n" -e "${n%/*}")
      [ "$c" = 1 ] || { echo "SELFTEST FAIL plan.txt has $n $c times for $k"; fail=1; }
    done < <("$nth" names "$base")
  done
else
  tsv=$RESULTS_DIR/nth-$SHARD.tsv
  "$nth" sweep "$base" "$tsv" "$kinds" "$scenarios" >"$RESULTS_DIR/sweep.txt" 2>"$RESULTS_DIR/stderr.txt" || fail=1
  cat "$RESULTS_DIR/sweep.txt"
  echo "=== places of panics"; grep '^panic at' "$RESULTS_DIR/stderr.txt" | sort | uniq -c | sort -rn | head -n 20
  # each call on the files, for the first problems
  grep -a '^PROBLEM .* ox N=' "$RESULTS_DIR/sweep.txt" | head -n 6 | sed -E 's#^PROBLEM ([^/]*)/([^/]*)/([^/]*)/([^ ]*) (orig|ox) N=([0-9]+).*#\5 \1 \2 \3 \4 \6#' |
    while read -r args; do
      echo "=== nth one $args"
      # shellcheck disable=SC2086
      "$nth" one "$base" $args 2>&1 | tail -n 120
    done
fi
echo "exit $fail"
exit $fail
