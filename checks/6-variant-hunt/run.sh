#!/usr/bin/env bash
# Check 6 (variant hunt on oxlift 0.2.0 and the new layout). Each folder beside
# this file is one line of attack with a part.sh that compares both engines and
# writes PART.tsv (SAME|DIFF|FLAKY, case, original, ox-sqlite). "env" runs last:
# it changes system memory settings for a moment and restores them.
# Exit 0 when every part ran, whether or not it found differences.
set -u
here=$(cd "$(dirname "$0")" && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
out=$RESULTS_DIR
fail=0
for part in os state oom env; do
  [ -f "$here/$part/part.sh" ] || continue
  mkdir -p "$out/$part"
  echo "=== $part"
  start=$(date +%s)
  ( cd "$here/$part" && RESULTS_DIR="$out/$part" timeout -k 10 1800 bash ./part.sh ) >"$out/$part/part.log" 2>&1
  rc=$?
  echo "$part: exit $rc after $(( $(date +%s) - start )) s"
  if [ -f "$out/$part/$part.tsv" ]; then
    cp "$out/$part/$part.tsv" "$out/$part.tsv"
    cut -f1 "$out/$part.tsv" | sort | uniq -c
  fi
  if [ $rc -ne 0 ] || [ ! -f "$out/$part.tsv" ]; then
    fail=1
    echo "--- last lines of $part"
    tail -n 120 "$out/$part/part.log"
  fi
done
exit $fail
