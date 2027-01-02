#!/usr/bin/env bash
# Check 6 (twentieth hunt / seventh code-diff variant hunt): targeted
# differential probes for oxlift 0.2.30 (00852431f0) on Linux:
#   - rusqlite: WindowAggregate empty/sliding/error/panic/reentrant frames (#259),
#     rarray caching & prepare_cached & edge values, function_text UTF-8/UTF-16/NULs,
#     vtab error/idxStr/rhs_value (#197/#204), and deep SQL stack usage on 2MB/512KB
#   - posix: unix-excl/unix-none/unix-dotfile/immutable (#247), 0-page DB concurrent
#     races (guard_without_pages / may_begin / journal_synced), hot journal &
#     zeroed WAL -shm recovery, /proc/locks >32KB churn, and EMFILE boundaries.
# Every shard writes PART.tsv: SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite.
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
