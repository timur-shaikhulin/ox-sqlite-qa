#!/usr/bin/env bash
# Check 6, third variant hunt: the code that fixed the bugs of the first two
# hunts. Each part (memory, files, api, rusqlite) is a folder with a part.sh
# that writes PART.tsv: SAME|DIFF|FLAKY, case, original, ox-sqlite.
# In CI each part has a runner of its own (SHARDS); without SHARD all run here.
# Exit 0 when the parts ran, whether or not they found differences; a part
# that meets its time limit is a failure of the check, not a result.
set -u
here=$(cd "$(dirname "$0")" && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
out=$(cd "$RESULTS_DIR" && pwd)
case "${SHARD:-}" in
  "") parts="memory files api rusqlite" ;;
  memory|files|api|rusqlite) parts=$SHARD ;;
  *) echo "HARNESS FAILURE: unknown shard $SHARD" >&2; exit 2 ;;
esac
fail=0
for part in $parts; do
  mkdir -p "$out/$part"
  echo "=== $part"
  start=$(date +%s)
  ( cd "$here/$part" && RESULTS_DIR="$out/$part" timeout -k 10 2700 bash ./part.sh ) >"$out/$part/part.log" 2>&1
  rc=$?
  echo "$part: exit $rc after $(( $(date +%s) - start )) s"
  if [ -s "$out/$part/$part.tsv" ]; then
    cp "$out/$part/$part.tsv" "$out/$part.tsv"
    cut -f1 "$out/$part.tsv" | sort | uniq -c
    grep -E '^(DIFF|FLAKY)' "$out/$part.tsv" | cut -c1-900
  fi
  if [ $rc -ne 0 ] || [ ! -s "$out/$part/$part.tsv" ]; then
    fail=1
    echo "--- last lines of $part"
    tail -n 150 "$out/$part/part.log"
  fi
done
exit $fail
