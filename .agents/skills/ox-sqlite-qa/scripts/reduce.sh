#!/usr/bin/env bash
# Shrink a scenario that shows a difference: drop lines one at a time while diff_run.sh
# still reports DIFF. Write scenarios with one statement per line for best results.
#
# Usage: reduce.sh SCENARIO.sql OUT.sql [SEED.db]
# Env:   MAX_RUNS (default 400), plus everything diff_run.sh reads.
# Exit:  0 reduced (OUT.sql still differs), 1 the scenario does not differ, 2 usage or harness error

set -u
here=$(cd "$(dirname "$0")" && pwd)
[ $# -ge 2 ] && [ -f "$1" ] || { echo "usage: $0 SCENARIO.sql OUT.sql [SEED.db]" >&2; exit 2; }
in=$1; out=$2; seed=${3:-}
MAX_RUNS=${MAX_RUNS:-400}
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT

differs() { # FILE -> 0 if DIFF
  if [ -n "$seed" ]; then "$here/diff_run.sh" "$1" "$seed" >/dev/null 2>&1; else "$here/diff_run.sh" "$1" >/dev/null 2>&1; fi
  [ $? -eq 1 ]
}
grep -v '^[[:space:]]*$' "$in" >"$work/cur.sql"
differs "$work/cur.sql" || { echo "not a DIFF: $in" >&2; exit 1; }
runs=0; changed=1
while [ $changed -eq 1 ] && [ $runs -lt "$MAX_RUNS" ]; do
  changed=0
  n=$(wc -l <"$work/cur.sql")
  i=$n
  while [ "$i" -ge 1 ] && [ $runs -lt "$MAX_RUNS" ]; do
    sed "${i}d" "$work/cur.sql" >"$work/try.sql"
    runs=$((runs + 1))
    if [ -s "$work/try.sql" ] && differs "$work/try.sql"; then
      cp "$work/try.sql" "$work/cur.sql"; changed=1
    fi
    i=$((i - 1))
  done
done
cp "$work/cur.sql" "$out"
echo "reduced $(grep -vc '^[[:space:]]*$' "$in") -> $(wc -l <"$out") lines in $runs runs: $out"
