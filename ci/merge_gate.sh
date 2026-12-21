#!/usr/bin/env bash
# Decides whether a check's pull request may be merged. It passes only when
#   - every difference CI found is triaged: it lives in regressions/N.sql and issue #N is an open bug;
#   - nothing is flaky or broken, and every check script of this pull request exited 0;
#   - the pull request body says "Goal reached: yes" and lists the issues it filed
#     ("Issues: #12, #13"), or says "Issues: none found".
# Env: GH_REPO (owner/name), PR_NUMBER, GH_TOKEN; BUG_REPO (owner/name): where the product's
# bugs are issues (the ox-sqlite repository; an issue not found there is looked for here, where
# bugs were filed before). Input: results/all.tsv, results/checks.tsv.
set -u
cd "$(dirname "$0")/.."
: "${GH_REPO:?}" "${PR_NUMBER:?}"
GH=${GH:-gh}
fail=0
no() { echo "::error::$*"; fail=1; }

issue_state() { # N -> "open|closed bug|nobug issue|pr", or "" if it does not exist
  # (closed as a known limitation: still there by the owner's decision, so it counts as open)
  local r s
  for r in ${BUG_REPO:-} "$GH_REPO"; do
    s=$($GH api "repos/$r/issues/$1" --jq '[(if ([.labels[].name]|index("known-limitation")) then "open" else .state end), (if ([.labels[].name]|index("bug")) then "bug" else "nobug" end), (if .pull_request then "pr" else "issue" end)] | join(" ")' 2>/dev/null || true)
    case "$s" in ""|*pr) ;; *) echo "$s"; return ;; esac
  done
  echo "${s:-}"
}

[ -f results/all.tsv ] || { no "results/all.tsv is missing: the suite did not run."; exit 1; }

while IFS=$'\t' read -r st path; do
  case "$path" in
    regressions/*)
      n=$(basename "$path" | sed -nE 's/^([0-9]+)([^0-9].*)?\.sql$/\1/p')
      [ -n "$n" ] || { no "$path: files in regressions/ are named ISSUE_NUMBER.sql"; continue; }
      state=$(issue_state "$n")
      case "$state" in
        "") no "$path: issue #$n does not exist"; continue ;;
        *pr) no "$path: #$n is a pull request, not an issue"; continue ;;
        *nobug*) no "$path: issue #$n has no 'bug' label"; continue ;;
      esac
      case "$st" in
        SAME) case "$state" in open*) echo "::notice::$path is SAME: issue #$n may be fixed" ;; esac ;;
        DIFF|XDIFF) case "$state" in closed*) no "$path still differs but issue #$n is closed: reopen it and add the label 'regression'" ;; esac ;;
        *) no "$path: $st" ;;
      esac ;;
    *)
      case "$st" in
        SAME) ;;
        DIFF|XDIFF) no "untriaged difference: $path. Minimize it, file an issue with the 'File issue' workflow, and move it to regressions/ISSUE_NUMBER.sql" ;;
        *) no "$path: $st. Fix or remove the scenario" ;;
      esac ;;
  esac
done <results/all.tsv

if [ -f results/checks.tsv ]; then
  while IFS=$'\t' read -r name rc; do
    [ "$rc" = 0 ] || no "check script checks/$name/run.sh exited $rc (see results/checks/$name/log.txt in the artifact)"
  done <results/checks.tsv
fi

body=$($GH api "repos/$GH_REPO/pulls/$PR_NUMBER" --jq '.body // ""' 2>/dev/null | tr -d '\r')
goal=$(printf '%s\n' "$body" | sed -nE 's/^\**Goal:\** *(.*)$/\1/Ip' | head -n 1)
case "$goal" in ""|"<"*) no "the pull request body has no 'Goal:' line" ;; esac
printf '%s\n' "$body" | grep -Eiq '^\**Goal reached:\** *yes' || no "the pull request body does not say 'Goal reached: yes'"
issues=$(printf '%s\n' "$body" | sed -nE 's/^\**Issues:\** *(.*)$/\1/Ip' | head -n 1)
if [ -z "$issues" ]; then
  no "the pull request body has no 'Issues:' line (list them as #N, or write 'none found')"
elif ! printf '%s' "$issues" | grep -Eiq '^none found'; then
  nums=$(printf '%s' "$issues" | grep -oE '#[0-9]+' | tr -d '#')
  [ -n "$nums" ] || no "'Issues:' lists no issue numbers"
  for n in $nums; do
    state=$(issue_state "$n")
    case "$state" in "") no "issue #$n in 'Issues:' does not exist" ;; *pr) no "#$n in 'Issues:' is a pull request" ;; esac
  done
fi
# every regression file added must be listed, so no issue is left out of the body
for f in regressions/*.sql; do
  [ -f "$f" ] || continue
  n=$(basename "$f" | sed -nE 's/^([0-9]+)([^0-9].*)?\.sql$/\1/p'); [ -n "$n" ] || continue
  if git diff --name-only --diff-filter=A "origin/${GITHUB_BASE_REF:-main}...HEAD" -- "$f" 2>/dev/null | grep -q .; then
    printf '%s' "$issues" | grep -Eq "#$n([^0-9]|$)" || no "$f was added here but #$n is not in the 'Issues:' line"
  fi
done

if [ $fail -eq 0 ]; then echo "MERGE GATE: PASS"; else echo "MERGE GATE: FAIL"; fi
exit $fail
