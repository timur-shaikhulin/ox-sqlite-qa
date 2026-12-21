#!/usr/bin/env bash
# The standard suite, run by CI on Linux x64 for every pull request, push and night:
#   1. every scenario in regressions/, corpus/ and candidates/ on both engines (diff_run)
#   2. cross-check (each engine reads the other's file) for regressions/ and corpus/
#   3. automatic reduction of differing candidates
#   4. the check scripts: checks/NAME/run.sh that this pull request touches
#      (on a nightly or manual run: every check that has a file named NIGHTLY)
# Writes results/ (uploaded as the artifact "results") and a job summary, and prints the
# logs of non-SAME cases and of the check scripts into the job log.
# Exit: 0 unless the harness itself failed. Differences are judged by ci/merge_gate.sh.
set -u
cd "$(dirname "$0")/.."
root=$PWD
S=$root/.agents/skills/ox-sqlite-qa/scripts
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}"
rm -rf results; mkdir -p results
all=results/all.tsv; : >"$all"
harness_error=0

for d in regressions corpus candidates; do
  [ -d "$d" ] && [ -n "$(find "$d" -name '*.sql' -print -quit)" ] || continue
  "$S/run_corpus.sh" "$d" "results/$d" >"results/$d.txt" 2>&1; rc=$?
  [ $rc -eq 2 ] && harness_error=1
  cut -f1,2 "results/$d/results.tsv" | sed "s#\t$root/#\t#" >>"$all"
done

for d in regressions corpus; do
  [ -d "$d" ] || continue
  while IFS= read -r -d '' sql; do
    seed="${sql%.sql}.db"; log="results/cross/$(echo "$sql" | tr '/' '_').log"; mkdir -p results/cross
    if [ -f "$seed" ]; then "$S/cross_check.sh" "$sql" "$seed" >"$log" 2>&1; else "$S/cross_check.sh" "$sql" >"$log" 2>&1; fi
    case $? in 0) rm -f "$log" ;; 1) printf 'XDIFF\t%s\n' "$sql" >>"$all" ;; *) printf 'ERROR\t%s\n' "$sql" >>"$all"; harness_error=1 ;; esac
  done < <(find "$d" -name '*.sql' -print0 | sort -z)
done

mkdir -p results/reduced; n=0
while IFS=$'\t' read -r st path; do
  [ "$st" = DIFF ] || continue
  case "$path" in candidates/*) ;; *) continue ;; esac
  [ "$(wc -l <"$path")" -le 300 ] && [ $n -lt 20 ] || continue
  seed="${path%.sql}.db"; [ -f "$seed" ] || seed=""
  "$S/reduce.sh" "$path" "results/reduced/$(basename "$path")" $seed >>results/reduce.txt 2>&1 || true
  n=$((n + 1))
done <"$all"

checks=()
if [ "${GITHUB_EVENT_NAME:-}" = pull_request ] && [ -n "${GITHUB_BASE_REF:-}" ]; then
  git fetch -q --depth 200 origin "$GITHUB_BASE_REF" 2>/dev/null || true
  while IFS= read -r name; do [ -n "$name" ] && [ -f "checks/$name/run.sh" ] && checks+=("$name"); done \
    < <(git diff --name-only "origin/$GITHUB_BASE_REF...HEAD" -- checks 2>/dev/null | cut -d/ -f2 | sort -u)
else
  for f in checks/*/NIGHTLY; do [ -f "$f" ] && checks+=("$(basename "$(dirname "$f")")"); done
fi
: >results/checks.tsv
for name in "${checks[@]}"; do
  export RESULTS_DIR="$root/results/checks/$name"; mkdir -p "$RESULTS_DIR"
  ( cd "checks/$name" && timeout "${CHECK_TIMEOUT:-18000}" bash ./run.sh ) >"$RESULTS_DIR/log.txt" 2>&1; rc=$?
  printf '%s\t%s\n' "$name" "$rc" >>results/checks.tsv
done

count() { grep -c "^$1"$'\t' "$all" || true; }
{
  echo "## QA suite (Linux x64)"
  echo
  echo "original: \`$("$ORIG_SQLITE3" :memory: 'select sqlite_source_id();' 2>&1 | cut -c1-60)\`"
  echo "ox-sqlite commit: \`$(cat "$(dirname "$OX_SQLITE3")/COMMIT" 2>/dev/null || echo unknown)\`"
  echo
  echo "| same | diff | cross-diff | flaky | error |"
  echo "|---|---|---|---|---|"
  echo "| $(count SAME) | $(count DIFF) | $(count XDIFF) | $(count FLAKY) | $(count ERROR) |"
  echo
  if grep -vq "^SAME" "$all"; then echo '```'; grep -v "^SAME" "$all" | head -n 100; echo '```'; fi
  if [ -s results/checks.tsv ]; then echo; echo "| check script | exit code |"; echo "|---|---|"; sed 's/^/| /; s/\t/ | /; s/$/ |/' results/checks.tsv; fi
} >results/summary.md
cat results/summary.md
[ -n "${GITHUB_STEP_SUMMARY:-}" ] && cat results/summary.md >>"$GITHUB_STEP_SUMMARY"
# The same details in the job log, for a reader who cannot download the artifact.
# Bounded per file. Workflow commands are switched off around the content, so that
# nothing a scenario or an engine printed is taken as a command by the runner.
show() { # FILE head|tail LINES
  [ -s "$1" ] || return 0
  local stop="qa-$$-$RANDOM$RANDOM"
  echo "::group::${1#results/} ($(wc -l <"$1") lines)"
  echo "::stop-commands::$stop"
  "$2" -n "$3" "$1" | cut -c1-2000
  echo "::$stop::"
  echo "::endgroup::"
}
while IFS= read -r -d '' f; do show "$f" head 80; done \
  < <(find results -path '*/logs/*.log' -not -path 'results/checks/*' -print0 2>/dev/null | sort -z)
for f in results/cross/*.log results/reduced/*.sql results/reduce.txt; do show "$f" head 80; done
for name in "${checks[@]}"; do
  show "results/checks/$name/log.txt" tail 1500
  for f in "results/checks/$name"/*.md "results/checks/$name"/*.tsv; do show "$f" head 1000; done
done
exit $harness_error
