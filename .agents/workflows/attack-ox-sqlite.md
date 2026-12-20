---
description: One realistic attack session on ox-sqlite (check 7), filing each confirmed bug as an issue
---

1. Use the `ox-sqlite-qa` skill and follow it exactly.
2. Run `source qa.env` and verify the setup as the skill says. If anything is missing, stop and report what.
3. Run the regression suite: `scripts/run_corpus.sh regressions`.
4. Read `coverage.md` and the open issues, so that you reach sources earlier sessions did not and avoid known bugs.
5. Work by `references/checks/realistic-attack.md`, aiming first at whatever changed recently (`references/checks/variant-hunt.md`, steps 1 and 2).
6. Every confirmed difference goes through "From a difference to an issue" in the skill, ending with `scripts/file_issue.sh`.
7. Stop after 10 new issues or when the session's budget is spent. Finish the session as the skill says.
