---
description: Take the next open check from PLAN.md, run it in CI as a pull request, file confirmed bugs as issues, and merge when the goal is reached
---

1. Use the `ox-sqlite-qa` skill and follow it exactly. Every check runs only in CI; locally use only `git` and `gh`.
2. Check `gh auth status`, then `git switch main && git pull`. Look at the last CI run on `main` (`gh run list --branch main --limit 1`): if it is red, that comes first. A scenario in `regressions/` that differs while its issue is closed is a regression: reopen the issue and add the label `regression`. Not one with the label `known-limitation`: the owner has accepted that difference, and the issue stays closed.
3. Continue your own open pull requests first (`gh pr list`). Otherwise open `PLAN.md` and take the first row whose status is not `done` and not `blocked`. Rows marked `continuous` are taken only when no row above them is open, starting with check 6 if anything changed since the commits recorded in `coverage.md`.
4. Do the check as "One check = one pull request" in the skill says: branch, pull request with a measurable goal, push, read the CI results, iterate.
5. Every confirmed difference goes through "From a difference to an issue", filed by the `File issue` workflow.
6. Merge only when the goal is reached, every finding is an issue, and every check of the pull request is green, the merge gate included. Otherwise leave it open and say what is missing.
7. Finish with the short summary for the product owner. Do not fix anything in ox-sqlite.
