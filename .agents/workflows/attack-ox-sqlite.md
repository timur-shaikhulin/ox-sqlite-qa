---
description: One realistic attack on ox-sqlite (check 7), run in CI as a pull request, with each confirmed bug filed as an issue
---

1. Use the `ox-sqlite-qa` skill and follow it exactly. Every check runs only in CI; locally use only `git` and `gh`.
2. Check `gh auth status`, then `git switch main && git pull`.
3. Read `coverage.md` and the open issues, so that you reach sources earlier sessions did not and avoid known bugs.
4. Pick one bounded target from `references/checks/realistic-attack.md` (one crate's tests, one feature, one sample database), aiming first at whatever changed recently. State it as the pull request's `Goal:`.
5. Work as "One check = one pull request" in the skill says. Every confirmed difference goes through "From a difference to an issue".
6. Merge only when the goal is reached, every finding is an issue, and the merge gate is green. Finish with the short summary.
