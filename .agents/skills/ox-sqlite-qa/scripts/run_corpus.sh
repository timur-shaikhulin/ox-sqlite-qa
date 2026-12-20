#!/usr/bin/env bash
# Run diff_run.sh over every .sql file under a folder, in parallel, and summarize.
#
# Usage: run_corpus.sh DIR [OUT_DIR]
#   A file NAME.sql is paired with NAME.db as its seed if that exists.
# Env:   JOBS (default: number of CPUs), plus everything diff_run.sh reads.
# Out:   OUT_DIR/results.tsv (status<TAB>file), OUT_DIR/logs/*.log for non-SAME cases.
# Exit:  0 all same, 1 at least one DIFF, 2 harness error, 3 only flaky cases besides SAME

set -u
here=$(cd "$(dirname "$0")" && pwd)
[ $# -ge 1 ] && [ -d "$1" ] || { echo "usage: $0 DIR [OUT_DIR]" >&2; exit 2; }
dir=$(realpath "$1")
out=${2:-"$dir/.results-$(date +%Y%m%d-%H%M%S)"}
mkdir -p "$out/logs"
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
