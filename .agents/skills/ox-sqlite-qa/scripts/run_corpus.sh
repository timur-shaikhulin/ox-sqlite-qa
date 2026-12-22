#!/usr/bin/env bash
# Run diff_run.sh over every .sql file under a folder, in parallel, and summarize.
#
# Usage: run_corpus.sh DIR [OUT_DIR]
#   A file NAME.sql is paired with NAME.db as its seed if that exists.
# Env:   JOBS (default: number of CPUs), plus everything diff_run.sh reads.
# Out:   OUT_DIR/results.tsv (status<TAB>file), OUT_DIR/logs/*.log for non-SAME cases.
#        A scenario that differs only by its time is run twice more with nothing beside it: DIFF
#        if it is slow both times, else SAME, and its log stays (jobs side by side slow each other).
# Exit:  0 all same, 1 at least one DIFF, 2 harness error, 3 only flaky cases besides SAME

set -u
here=$(cd "$(dirname "$0")" && pwd)
[ $# -ge 1 ] && [ -d "$1" ] || { echo "usage: $0 DIR [OUT_DIR]" >&2; exit 2; }
dir=$(realpath "$1")
out=${2:-"$dir/.results-$(date +%Y%m%d-%H%M%S)"}
mkdir -p "$out/logs" "$out/alone/logs"
out=$(realpath "$out")
JOBS=${JOBS:-}; [ -n "$JOBS" ] || JOBS=$(nproc)

one() {
  local sql="$1" out="$2" here="$3" seed rc log name
  seed="${sql%.sql}.db"
  name=$(echo "$sql" | sha256sum | cut -c1-12)
  log="$out/logs/$name.log"
  if [ -f "$seed" ]; then "$here/diff_run.sh" "$sql" "$seed" >"$log" 2>&1; else "$here/diff_run.sh" "$sql" >"$log" 2>&1; fi
  rc=$?
  case $rc in
    0) echo -e "SAME\t$sql"; rm -f "$log" ;;
    1) echo -e "DIFF\t$sql\t$log" ;;
    3) echo -e "FLAKY\t$sql\t$log" ;;
    *) echo -e "ERROR\t$sql\t$log" ;;
  esac
}
export -f one

find "$dir" -type f -name '*.sql' -not -path '*/.results-*' -print0 | sort -z \
  | xargs -0 -r -I{} -P "$JOBS" bash -c 'one "$1" "$2" "$3"' _ {} "$out" "$here" >"$out/results.tsv"

# only_slow LOG: the one difference is the time
only_slow() { grep -q '^=== performance: ' "$1" && [ "$(grep -c '^=== ' "$1")" = 1 ]; }
: >"$out/results.new"
while IFS=$'\t' read -r st sql log; do
  if [ "$st" = DIFF ] && only_slow "$log"; then
    for again in 1 2; do
      echo "--- run $again alone:" >>"$log"
      line=$(one "$sql" "$out/alone" "$here"); st=${line%%$'\t'*}
      other=${line##*$'\t'}
      # done if it was fast, or if it differs by more than its time: that counts at once
      more=1; [ "$st" = DIFF ] && only_slow "$other" && more=0
      [ "$st" = SAME ] || { cat "$other" >>"$log"; rm -f "$other"; }
      [ $more = 0 ] || break
    done
    if [ "$st" = SAME ]; then echo "not slow alone: SAME" >>"$log"; echo "slow only beside other jobs: $sql"; fi
  fi
  if [ "$st" = SAME ]; then printf 'SAME\t%s\n' "$sql"; else printf '%s\t%s\t%s\n' "$st" "$sql" "$log"; fi >>"$out/results.new"
done <"$out/results.tsv"
mv "$out/results.new" "$out/results.tsv"; rm -rf "$out/alone"

total=$(wc -l <"$out/results.tsv")
count() { grep -c "^$1"$'\t' "$out/results.tsv" || true; }
same=$(count SAME); diff=$(count DIFF); flaky=$(count FLAKY); err=$(count ERROR)
echo "scenarios: $total  same: $same  diff: $diff  flaky: $flaky  error: $err"
echo "results: $out/results.tsv"
grep -v "^SAME" "$out/results.tsv" | cut -f1,2 | head -n 50
[ "$err" -gt 0 ] && exit 2
[ "$diff" -gt 0 ] && exit 1
[ "$flaky" -gt 0 ] && exit 3
exit 0
