#!/usr/bin/env bash
# Puts the shards' exit codes into results/checks.tsv, where the merge gate and the verdict read
# them. Input: results/ with the artifacts of the suite and of every shard, and EXPECTED, the
# lines "CHECK<TAB>SHARD<TAB>RUNNER" that had to run. A shard without a result counts as failed.
set -u
cd "$(dirname "$0")/.."
[ -f results/checks.tsv ] || { echo "::error::results/checks.tsv is missing: the suite did not finish."; exit 1; }
while IFS=$'\t' read -r check shard _; do
  [ -n "$check" ] || continue
  rc=$(cat "results/shards/$check@$shard" 2>/dev/null)
  case "$rc" in ""|*[!0-9]*) rc=missing; echo "::error::shard $shard of $check left no result" ;; esac
  printf '%s (shard %s)\t%s\n' "$check" "$shard" "$rc" >>results/checks.tsv
done <<<"${EXPECTED:-}"
{ echo "| check script | exit code |"; echo "|---|---|"; sed 's/^/| /; s/\t/ | /; s/$/ |/' results/checks.tsv; } | tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}"
