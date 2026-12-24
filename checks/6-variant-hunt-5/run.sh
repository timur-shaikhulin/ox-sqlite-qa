#!/usr/bin/env bash
# Check 6, fifth variant hunt: the code that fixed the bugs of the fourth hunt
# (oxlift 0.2.17 to 0.2.22).
# Shard again-N: the whole N-th hunt once more on this version, again-4-PART:
# one part of the fourth; a difference there is a bug that is still open, a fix
# that is not complete, or accepted.
# Every other shard is a folder with a part.sh that writes PART.tsv:
# SAME|DIFF|FLAKY, case, original, ox-sqlite.
# In CI each shard has a runner of its own (SHARDS); without SHARD all run here.
# Exit 0 when the parts ran, whether or not they found differences; a part
# that meets its time limit is a failure of the check, not a result.
set -u
here=$(cd "$(dirname "$0")" && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
out=$(cd "$RESULTS_DIR" && pwd)
all=$(grep -vE '^(#|$)' "$here/SHARDS")
parts=${SHARD:-$all}
unset SHARD
fail=0
for part in $parts; do
  grep -qxF -- "$part" <<<"$all" || { echo "HARNESS FAILURE: unknown shard $part" >&2; exit 2; }
  mkdir -p "$out/$part"
  echo "=== $part"
  start=$(date +%s)
  case $part in
    again-1) dir=$here/../6-variant-hunt script=run.sh limit=9000 ;;
    again-2|again-3) dir=$here/../6-variant-hunt-${part#again-} script=run.sh limit=11000 ;;
    again-4-*) dir=$here/../6-variant-hunt-4/${part#again-4-} script=part.sh limit=2700 ;;
    *) dir=$here/$part script=part.sh limit=2700 ;;
  esac
  ( cd "$dir" && RESULTS_DIR="$out/$part" timeout -k 10 $limit bash "./$script" ) >"$out/$part/part.log" 2>&1
  rc=$?
  echo "$part: exit $rc after $(( $(date +%s) - start )) s"
  n=0
  for tsv in "$out/$part"/*.tsv; do
    [ -s "$tsv" ] || continue
    n=$((n + 1))
    echo "--- $(basename "$tsv")"
    cut -f1 "$tsv" | sort | uniq -c
    grep -E '^(DIFF|FLAKY)' "$tsv" | cut -c1-3000
  done
  # what a slow case took, for the parts that log it
  grep -E '^[a-z_0-9]+: (ns: )?original [][0-9 ]' "$out/$part/part.log" | cut -c1-300 | sed 's/^/TIME /' || true
  if [ $rc -ne 0 ] || [ $n -eq 0 ]; then
    fail=1
    echo "--- errors of the compiler in $part"
    grep -E -A12 '^error' "$out/$part/part.log" | cut -c1-300 | head -n 150
    echo "--- last lines of $part"
    tail -n 150 "$out/$part/part.log"
  fi
done
exit $fail
