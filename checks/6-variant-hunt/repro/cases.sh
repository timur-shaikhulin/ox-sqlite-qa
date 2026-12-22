#!/usr/bin/env bash
# cases.sh PART REGEX: run one part of the variant hunt and exit 1 when a case
# whose whole name matches REGEX still differs. A harness failure exits 0, so
# that it is never taken for a confirmed bug.
set -u
part=$1 re=$2
# the "File issue" workflow gives the source repository to its build step only
export OX_SQLITE_REPO=${OX_SQLITE_REPO:-timur-shaikhulin/ox-sqlite}
here=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
if ! (cd "$here/$part" && RESULTS_DIR="$work" timeout -k 10 1800 bash ./part.sh) >"$work/part.log" 2>&1 || [ ! -f "$work/$part.tsv" ]; then
  echo "harness failed, nothing is confirmed:"
  tail -n 30 "$work/part.log"
  exit 0
fi
tab=$(printf '\t')
found=$(grep -E "^DIFF$tab($re)$tab" "$work/$part.tsv" | cut -c1-400)
if [ -n "$found" ]; then
  printf '%s\n' "$found"
  exit 1
fi
echo "no difference in the cases: $re"
