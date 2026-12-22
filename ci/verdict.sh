#!/usr/bin/env bash
# The verdict of a run outside a pull request (nightly, manual, push), and what follows from it:
#   - it passes only when every difference is a known bug (regressions/N.sql, issue #N open, or
#     closed as a known limitation), nothing is flaky or broken, and every check script exited 0;
#   - a bug whose every file in regressions/ is SAME is fixed: its issue is closed, with the
#     ox-sqlite commit that has the fix. Not one labelled "performance": a time near the limit
#     (PERF_RATIO) is SAME in one run and not in the next, so it is closed by who measured it;
#   - a closed bug that differs again is reopened with the label "regression", and the run fails.
# Issues are changed only when CHANGE_ISSUES=1 (ox-sqlite's main was tested, with BUG_TOKEN).
# Env: BUG_REPO (owner/name), GH_TOKEN, OX_COMMIT, RUN_URL. Input: results/all.tsv, results/checks.tsv.
set -u
cd "$(dirname "$0")/.."
: "${BUG_REPO:?}" "${OX_COMMIT:?}"
GH=${GH:-gh}
fail=0
no() { echo "::error::$*"; fail=1; }
change() { if [ "${CHANGE_ISSUES:-0}" = 1 ]; then "$GH" "$@" || no "gh $1 $2 $3 failed"; else echo "(not done: CHANGE_ISSUES is off) gh $1 $2 $3"; fi; }

[ -f results/all.tsv ] || { no "results/all.tsv is missing: the suite did not run."; exit 1; }

while IFS=$'\t' read -r st path; do
  case "$path" in regressions/*) continue ;; esac
  [ "$st" = SAME ] || no "$st: $path"
done <results/all.tsv
if [ -f results/checks.tsv ]; then
  while IFS=$'\t' read -r name rc; do [ "$rc" = 0 ] || no "check script checks/$name/run.sh exited $rc"; done <results/checks.tsv
fi

nums=$(cut -f2 results/all.tsv | sed -nE 's#^regressions/([0-9]+)([^0-9].*)?\.sql$#\1#p' | sort -un)
for n in $nums; do
  others=$(awk -F'\t' -v n="$n" '$2 ~ "^regressions/" n "([^0-9].*)?\\.sql$" && $1 != "SAME" {print $1}' results/all.tsv | sort -u | tr '\n' ' ')
  state=$($GH api "repos/$BUG_REPO/issues/$n" --jq '[.state, (if ([.labels[].name]|index("known-limitation")) then "limitation" elif ([.labels[].name]|index("performance")) then "performance" else "bug" end), (if .pull_request then "pr" else "issue" end)] | join(" ")' 2>/dev/null || true)
  case "$others" in *FLAKY*|*ERROR*) no "#$n: its reproduction is $others"; continue ;; esac
  case "$state:$others" in
    *" pr:"*|:*) no "regressions/$n: #$n is no issue of $BUG_REPO" ;;
    "open performance "*:) echo "#$n: a slow one that was fast enough in this run: left open, closed by who measures it" ;;
    "open "*:)
      echo "#$n: every reproduction gives the original's result: fixed"
      change issue close "$n" -R "$BUG_REPO" --reason completed --comment "Fixed: every reproduction of this issue gives SQLite's result at ox-sqlite $OX_COMMIT ([run](${RUN_URL:-})). The reproductions stay in QA's regressions/, so it is reopened if it comes back." ;;
    "closed "*:) echo "#$n: fixed, and still so" ;;
    "closed limitation issue:"*) echo "#$n: a known limitation, still there" ;;
    "closed "*)
      no "#$n is closed and differs again"
      change issue reopen "$n" -R "$BUG_REPO" --comment "It is back: a reproduction differs from SQLite again at ox-sqlite $OX_COMMIT ([run](${RUN_URL:-}))."
      change issue edit "$n" -R "$BUG_REPO" --add-label regression ;;
    *) echo "#$n: a known, open bug" ;;
  esac
done
if [ $fail -eq 0 ]; then echo "VERDICT: PASS ($OX_COMMIT)"; else echo "VERDICT: FAIL ($OX_COMMIT)"; fi
exit $fail
