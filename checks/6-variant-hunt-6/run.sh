#!/usr/bin/env bash
# Check 6 (eighteenth variant hunt): targeted differential probes for oxlift
# 0.2.28 (posix.rs folder locking, /proc/locks, WAL rollback, unbar/exchange)
# and oxlift 0.2.29 (chunked backup, lazy preupdate hook, OR FAIL / FK /
# commit_hook error retention, posix::access EMFILE, RowValues step_row).
# Every shard is a folder with a part.sh that writes PART.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
# In CI each shard has a runner of its own (SHARDS); without SHARD all run here.
# Exit 0 when the parts ran, whether or not they found differences.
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
  ( cd "$here/$part" && RESULTS_DIR="$out/$part" timeout -k 10 1800 bash ./part.sh ) >"$out/$part/part.log" 2>&1
  rc=$?
  echo "$part: exit $rc after $(( $(date +%s) - start )) s"
  if [ -s "$out/$part/$part.tsv" ]; then
    cut -f1 "$out/$part/$part.tsv" | sort | uniq -c
    cut -c1-3000 "$out/$part/$part.tsv"
  else
    rc=1
  fi
  grep -E '^TIME ' "$out/$part/part.log" || true
  if [ $rc -ne 0 ]; then
    fail=1
    tail -n 150 "$out/$part/part.log"
  fi
done
exit $fail
