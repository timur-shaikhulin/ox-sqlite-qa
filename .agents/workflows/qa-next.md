---
description: Take the next open check from PLAN.md and work on it, filing confirmed bugs as issues
---

1. Use the `ox-sqlite-qa` skill and follow it exactly.
2. Run `source qa.env` and verify the setup as the skill says. If anything is missing, stop and report what.
3. Run the regression suite: `scripts/run_corpus.sh regressions`. A DIFF on a closed issue is a regression: comment on that issue and add the label `regression`.
4. Open `PLAN.md`. Take the first row whose status is not `done` and not `blocked`. Rows marked `continuous` are taken only when no row above them is open, starting with check 6 if anything changed since the commits recorded in `coverage.md`.
5. Read that check's page under `references/checks/` and do the work. Set the row to `in progress` first.
6. Every confirmed difference goes through "From a difference to an issue" in the skill, ending with `scripts/file_issue.sh`.
7. If the check cannot run, open a `qa-gap` issue, set the row to `blocked #N` and take the next row.
8. Finish the session as the skill says: update `PLAN.md` and `coverage.md`, commit, push, and give the short summary. Do not fix anything and do not open pull requests.
