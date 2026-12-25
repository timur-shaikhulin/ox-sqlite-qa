#!/usr/bin/env bash
# repro.sh PART REGEX [TEXT]: run one part of this check and exit 1 when a case
# whose whole name matches REGEX still differs (and TEXT is in its line). A
# harness failure exits 0, so that
# it is never taken for a confirmed bug.
set -u
part=${1:?part} re=${2:?regex} text=${3:-}
# the "File issue" workflow gives the source repository to its build step only
export OX_SQLITE_REPO=${OX_SQLITE_REPO:-timur-shaikhulin/ox-sqlite}
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if ! (cd "$here/$part" && RESULTS_DIR="$work" timeout -k 10 1800 bash ./part.sh) >"$work/part.log" 2>&1 || [ ! -s "$work/$part.tsv" ]; then
  echo "harness failed, nothing is confirmed:"
  tail -n 30 "$work/part.log"
  exit 0
fi
tab=$(printf '\t')
# (not `if grep | cut`: the status would be cut's, which is always 0)
found=$(grep -E "^DIFF$tab($re)$tab" "$work/$part.tsv" | grep -F -- "$text" | cut -c1-600)
if [ -n "$found" ]; then
  printf '%s\n' "$found"
  exit 1
fi
echo "no difference in the cases: $re${text:+, with \"$text\"}"
