#!/usr/bin/env bash
# Check 6, second variant hunt: the same program on the original SQLite and on
# ox-sqlite. Each part (api, speed, tz) is a folder with a part.sh that writes
# PART.tsv: SAME|DIFF|FLAKY, case, original, ox-sqlite.
# Exit 0 when every part ran, whether or not it found differences.
# The time limits of the parts add up to less than 40 minutes; a part that
# meets its limit is a failure of the check, not a result.
set -u
here=$(cd "$(dirname "$0")" && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
out=$(cd "$RESULTS_DIR" && pwd)
fail=0
echo "=== limit"; ( cd "$here/limit" && timeout 900 bash ./part.sh ) 2>&1
for part in api speed tz; do
  case $part in api) limit=600 ;; speed) limit=1200 ;; *) limit=500 ;; esac
  mkdir -p "$out/$part"
  echo "=== $part"
  start=$(date +%s)
  ( cd "$here/$part" && RESULTS_DIR="$out/$part" timeout -k 10 $limit bash ./part.sh ) >"$out/$part/part.log" 2>&1
  rc=$?
  echo "$part: exit $rc after $(( $(date +%s) - start )) s"
  if [ -s "$out/$part/$part.tsv" ]; then
    cp "$out/$part/$part.tsv" "$out/$part.tsv"
    cut -f1 "$out/$part.tsv" | sort | uniq -c
    grep -E '^(DIFF|FLAKY)' "$out/$part.tsv" | cut -c1-600
  fi
  if [ -f "$out/$part/skipped.txt" ]; then cat "$out/$part/skipped.txt"; fi
  if [ $rc -ne 0 ] || [ ! -s "$out/$part/$part.tsv" ]; then
    fail=1
    echo "--- last lines of $part"
    tail -n 120 "$out/$part/part.log"
  fi
done
exit $fail
