#!/usr/bin/env bash
# Runs the kept reproductions of this shard; each exits non-zero while its bug exists.
set -u
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../.." && pwd)
mkdir -p "$RESULTS_DIR"; out=$(cd "$RESULTS_DIR" && pwd)
while IFS=$'\t' read -r g x n <&3; do
  [ "$g" = "$SHARD" ] || continue
  t=$SECONDS
  (cd "$root" && timeout -k 10 3000 bash "$x") >"$out/one.log" 2>&1 </dev/null; rc=$?
  h=""; grep -q "harness failed" "$out/one.log" && h=" HARNESS"
  echo "REPRO $n $x exit $rc$h $((SECONDS-t))s"
  echo "::group::$x"; tail -n 90 "$out/one.log" | cut -c1-900; echo "::endgroup::"
done 3<"$here/list.tsv" | tee "$out/summary.md"
