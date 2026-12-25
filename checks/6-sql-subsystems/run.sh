#!/usr/bin/env bash
# Check 6 (19th variant hunt): Deep SQL Engine Subsystems Differential Hunt.
# Shards: jsonb, fts, rtree_stat4, modern_sql (listed in SHARDS).
# Compares $ORIG_SQLITE3 and $OX_SQLITE3 via diff_run.sh and cross_check.sh.
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
S="$root/.agents/skills/ox-sqlite-qa/scripts"

: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
out=$(cd "$RESULTS_DIR" && pwd)

all=$(grep -vE '^(#|$)' "$here/SHARDS")
target=${SHARD:-${1:-}}
if [ -n "$target" ]; then
  shards="$target"
else
  shards="$all"
fi

JOBS=${JOBS:-$(nproc)}
overall_rc=0

run_one_shard() {
  local shard="$1"
  local sout="$out/$shard"
  local work
  work=$(mktemp -d)
  trap 'rm -rf "$work"' RETURN

  mkdir -p "$sout/logs" "$sout/alone"
  echo "=== shard: $shard (jobs=$JOBS) ==="
  local t0
  t0=$(date +%s)

  if ! python3 -B "$here/gen_cases.py" --shard "$shard" --out "$work/cases" --meta "$sout/meta.json"; then
    echo "HARNESS FAILURE: gen_cases.py failed for shard $shard" >&2
    return 2
  fi

  local diff_tsv="$work/diff.raw.tsv"
  : >"$diff_tsv"

  run_diff_one() {
    local sql="$1" ldir="$2" scripts="$3"
    local name rc log
    name=$(basename "$sql" .sql)
    log="$ldir/${name}.diff.log"
    "$scripts/diff_run.sh" "$sql" >"$log" 2>&1
    rc=$?
    case $rc in
      0) printf 'SAME\t%s\t%s\n' "$name" "$log" ;;
      1) printf 'DIFF\t%s\t%s\n' "$name" "$log" ;;
      3) printf 'FLAKY\t%s\t%s\n' "$name" "$log" ;;
      *) printf 'ERROR\t%s\t%s\n' "$name" "$log" ;;
    esac
  }
  export -f run_diff_one

  find "$work/cases" -maxdepth 1 -type f -name '*.sql' -print0 | sort -z \
    | xargs -0 -r -I{} -P "$JOBS" bash -c 'run_diff_one "$1" "$2" "$3"' _ {} "$sout/logs" "$S" >"$diff_tsv"

  # Re-check slow-only DIFFs alone (same heuristic as run_corpus.sh)
  only_slow() { grep -q '^=== performance: ' "$1" && [ "$(grep -c '^=== ' "$1")" = 1 ]; }

  local final_diff="$work/diff.tsv"
  : >"$final_diff"
  while IFS=$'\t' read -r st name log; do
    local sql="$work/cases/${name}.sql"
    if [ "$st" = DIFF ] && only_slow "$log"; then
      local again line other more
      for again in 1 2; do
        echo "--- run $again alone:" >>"$log"
        line=$(run_diff_one "$sql" "$sout/alone" "$S")
        st=${line%%$'\t'*}
        other=${line##*$'\t'}
        more=1
        if [ "$st" = DIFF ] && only_slow "$other"; then
          more=0
        fi
        if [ "$st" != SAME ]; then
          cat "$other" >>"$log"
        fi
        rm -f "$other"
        [ "$more" = 0 ] || break
      done
      if [ "$st" = SAME ]; then
        echo "not slow alone: SAME" >>"$log"
      fi
    fi

    if [ "$st" = SAME ]; then
      rm -f "$log"
    fi

    local oms="" xms=""
    if [ -f "$log" ]; then
      oms=$(sed -nE 's/^time: original ([0-9]+) ms, ox-sqlite ([0-9]+) ms$/\1/p' "$log" | tail -n 1)
      xms=$(sed -nE 's/^time: original ([0-9]+) ms, ox-sqlite ([0-9]+) ms$/\2/p' "$log" | tail -n 1)
    fi
    printf '%s\t%s\t%s\t%s\t%s\n' "$st" "$name" "${oms:-0}" "${xms:-0}" "$log" >>"$final_diff"
  done <"$diff_tsv"
  rm -rf "$sout/alone"

  # Run cross_check.sh on all generated cases
  run_xcheck_one() {
    local sql="$1" ldir="$2" scripts="$3"
    local name rc log
    name=$(basename "$sql" .sql)
    log="$ldir/${name}.xcheck.log"
    "$scripts/cross_check.sh" "$sql" >"$log" 2>&1
    rc=$?
    case $rc in
      0) rm -f "$log"; printf 'SAME\t%s\t\n' "$name" ;;
      1) printf 'XDIFF\t%s\t%s\n' "$name" "$log" ;;
      *) printf 'ERROR\t%s\t%s\n' "$name" "$log" ;;
    esac
  }
  export -f run_xcheck_one

  local xcheck_tsv="$work/xcheck.tsv"
  find "$work/cases" -maxdepth 1 -type f -name '*.sql' -print0 | sort -z \
    | xargs -0 -r -I{} -P "$JOBS" bash -c 'run_xcheck_one "$1" "$2" "$3"' _ {} "$sout/logs" "$S" >"$xcheck_tsv"

  # Classify known issues & write final results.tsv + summary
  local rc=0
  python3 -B "$here/classify.py" \
    --shard "$shard" \
    --cases "$work/cases" \
    --diff-tsv "$final_diff" \
    --xcheck-tsv "$xcheck_tsv" \
    --known "$here/known.json" \
    --meta "$sout/meta.json" \
    --out-tsv "$sout/results.tsv" \
    --out-summary "$sout/summary.txt" \
    --elapsed "$(( $(date +%s) - t0 ))" || rc=$?

  cat "$sout/summary.txt"
  return "$rc"
}

for shard in $shards; do
  grep -qxF -- "$shard" <<<"$all" || { echo "HARNESS FAILURE: unknown shard $shard" >&2; exit 2; }
  if ! run_one_shard "$shard"; then
    overall_rc=1
  fi
done

exit "$overall_rc"
