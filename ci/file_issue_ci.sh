#!/usr/bin/env bash
# Called by the "File issue" workflow. Confirms the bug in CI and creates the issue,
# with links to the CI logs, then comments the issue link on the pull request.
# Env (from workflow inputs): IN_TITLE IN_BODY IN_REPRO IN_SEED IN_SCRIPT IN_LABELS IN_CROSS IN_PR IN_FOUND_RUN
set -u
cd "$(dirname "$0")/.."
S=.agents/skills/ox-sqlite-qa/scripts
run_url="$GITHUB_SERVER_URL/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID"
args=(--title "$IN_TITLE" --body "$IN_BODY")
[ -n "${IN_REPRO:-}" ] && args+=(--repro "$IN_REPRO")
[ -n "${IN_SEED:-}" ] && args+=(--seed "$IN_SEED")
if [ -n "${IN_SCRIPT:-}" ]; then
  case "$IN_SCRIPT" in checks/*|candidates/*|regressions/*) ;; *) echo "::error::script must be a file under checks/, candidates/ or regressions/"; exit 2 ;; esac
  [ -f "$IN_SCRIPT" ] || { echo "::error::script not found: $IN_SCRIPT"; exit 2; }
  args+=(--command "bash $(printf '%q' "$IN_SCRIPT")")
fi
[ "${IN_CROSS:-false}" = true ] && args+=(--cross)
IFS=',' read -ra labs <<<"${IN_LABELS:-}"
for l in "${labs[@]}"; do l=$(echo "$l" | xargs); [ -n "$l" ] && args+=(--label "$l"); done

footer="## CI logs

- Confirmed twice in CI (Linux x64): $run_url"
[ -n "${IN_FOUND_RUN:-}" ] && footer="$footer
- Run that found it: $IN_FOUND_RUN"
[ -n "${IN_PR:-}" ] && footer="$footer
- Check: #$IN_PR"
footer="$footer
- Versions: original \`$("$ORIG_SQLITE3" :memory: 'select sqlite_source_id();' 2>&1 | cut -c1-60)\`, ox-sqlite commit \`$(cat "$(dirname "$OX_SQLITE3")/COMMIT" 2>/dev/null || echo unknown)\`, branch \`$GITHUB_REF_NAME\` at \`${GITHUB_SHA:0:12}\`"
export ISSUE_FOOTER="$footer" QA_REPO="$GITHUB_REPOSITORY"

out=$("$S/file_issue.sh" "${args[@]}" 2>&1); rc=$?
echo "$out"
url=$(echo "$out" | grep -oE "https://github.com/[^ ]+/issues/[0-9]+" | tail -n 1)
{
  if [ $rc -eq 0 ] && [ -n "$url" ]; then echo "Issue created: $url"; else echo "No issue created (exit $rc)"; echo '```'; echo "$out" | tail -n 20; echo '```'; fi
} >>"$GITHUB_STEP_SUMMARY"
if [ -n "${IN_PR:-}" ]; then
  if [ $rc -eq 0 ] && [ -n "$url" ]; then msg="Filed $url for \`${IN_REPRO:-$IN_SCRIPT}\`. [CI log]($run_url)"
  else msg="Not filed: \`${IN_REPRO:-$IN_SCRIPT}\` was not confirmed in CI (exit $rc). [CI log]($run_url)"; fi
  gh pr comment "$IN_PR" --repo "$GITHUB_REPOSITORY" --body "$msg" || true
fi
exit $rc
