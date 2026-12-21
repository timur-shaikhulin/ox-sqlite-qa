#!/usr/bin/env bash
# Create a bug issue, but only after the difference is confirmed by rerunning it.
# This is the only way a bug issue may be created.
#
# Usage:
#   file_issue.sh --title T --body BODY.md --repro REPRO.sql [--seed SEED.db] --label L [--label L ...]
#   file_issue.sh --title T --body BODY.md --command "CMD" --label L [--label L ...]
#     --repro    confirmed when diff_run.sh reports DIFF twice in a row (or cross_check.sh, with --cross)
#     --command  confirmed when CMD exits non-zero twice in a row (for bugs with no shell repro)
# Issues are created only from CI (GitHub Actions), by the "File issue" workflow.
# Env: QA_REPO (default timur-shaikhulin/ox-sqlite-qa), DRY_RUN=1 to stop before creating,
#      ISSUE_FOOTER (text appended to the body, e.g. links to the CI logs).
#      The harness output of the confirming run is always appended.
# Exit: 0 created (or would create), 1 not confirmed, 2 usage or harness error

set -u
here=$(cd "$(dirname "$0")" && pwd)
QA_REPO=${QA_REPO:-timur-shaikhulin/ox-sqlite-qa}
title="" body="" repro="" seed="" command="" cross=0
labels=(bug)
while [ $# -gt 0 ]; do
  case "$1" in
    --title) title=$2; shift 2 ;;
    --body) body=$2; shift 2 ;;
    --repro) repro=$2; shift 2 ;;
    --seed) seed=$2; shift 2 ;;
    --command) command=$2; shift 2 ;;
    --label) labels+=("$2"); shift 2 ;;
    --cross) cross=1; shift ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
[ -n "$title" ] && [ -f "$body" ] || { echo "need --title and an existing --body file" >&2; exit 2; }
[ -n "$repro" ] || [ -n "$command" ] || { echo "need --repro or --command" >&2; exit 2; }
for section in "## Minimal reproduction" "## Expected" "## Actual"; do
  grep -q "^$section" "$body" || { echo "body is missing the section: $section" >&2; exit 2; }
done
if grep -q "likelihood:LEVEL\|NNN\|verbatim output, error or file hash" "$body"; then
  echo "body still contains template placeholders" >&2; exit 2
fi
has_likelihood=0
for l in "${labels[@]}"; do case "$l" in likelihood:high|likelihood:medium|likelihood:low) has_likelihood=1 ;; esac; done
[ $has_likelihood -eq 1 ] || { echo "need one --label likelihood:high|medium|low" >&2; exit 2; }

confirm_once() {
  if [ -n "$repro" ]; then
    [ -f "$repro" ] || { echo "repro not found: $repro" >&2; return 2; }
    local tool="$here/diff_run.sh"; [ $cross -eq 1 ] && tool="$here/cross_check.sh"
    if [ -n "$seed" ]; then "$tool" "$repro" "$seed"; else "$tool" "$repro"; fi
    return $?
  else
    bash -c "$command"; local rc=$?
    [ $rc -ne 0 ] && return 1
    return 0
  fi
}
if [ "${DRY_RUN:-0}" != 1 ] && [ "${GITHUB_ACTIONS:-}" != true ]; then
  echo "Issues are created only from CI: run the 'File issue' workflow (gh workflow run file-issue.yml ...)." >&2; exit 2
fi
for attempt in 1 2; do
  confirm_once >/tmp/file_issue.$$.log 2>&1; rc=$?
  if [ $rc -ne 1 ]; then
    case $rc in
      0) echo "NOT CONFIRMED (run $attempt): no difference. No issue created." ;;
      3) echo "NOT CONFIRMED (run $attempt): flaky scenario. No issue created." ;;
      *) echo "NOT CONFIRMED (run $attempt): harness error $rc. No issue created."; tail -n 5 /tmp/file_issue.$$.log ;;
    esac
    rm -f /tmp/file_issue.$$.log; exit $([ $rc -eq 0 ] || [ $rc -eq 3 ] && echo 1 || echo 2)
  fi
done
echo "CONFIRMED twice."
full=$(mktemp)
{
  cat "$body"
  printf '\n## Harness output\n\n```\n'
  sed -e 's#/tmp/tmp\.[A-Za-z0-9]*##g' /tmp/file_issue.$$.log | head -n 80
  printf '```\n'
  [ -n "${ISSUE_FOOTER:-}" ] && printf '\n%s\n' "$ISSUE_FOOTER"
} >"$full"
rm -f /tmp/file_issue.$$.log

# (a bug of the product is an issue of the ox-sqlite repository when CI has a token for it:
# BUG_REPO with BUG_TOKEN as GH_TOKEN; else here, to be moved)
args=(--repo "${BUG_REPO:-$QA_REPO}" --title "$title" --body-file "$full")
for l in "${labels[@]}"; do args+=(--label "$l"); done
if [ "${DRY_RUN:-0}" = 1 ]; then echo "DRY_RUN: gh issue create ${args[*]}"; echo "--- body:"; cat "$full"; exit 0; fi
gh issue create "${args[@]}"
