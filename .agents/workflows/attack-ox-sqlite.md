---
description: Run one attack session on ox-sqlite against the original SQLite and file each bug as a GitHub issue
---

1. Use the `ox-sqlite-attack` skill and follow it exactly.
2. Check that `ORIG_SQLITE3` and `OX_SQLITE3` are set and run the same SQLite version, that `scripts/diff_run.sh` gives SAME on `select 1;`, and that `gh auth status` shows access to `timur-shaikhulin/ox-sqlite-qa`. If any check fails, stop and report.
3. Read `coverage.md` and the open issues (`gh issue list --repo timur-shaikhulin/ox-sqlite-qa --label bug --limit 100`). Pick the seed sources that earlier sessions did not reach, and avoid re-finding known bugs.
4. Read the latest commits of the translator, the mappings and ox-sqlite, and note which SQLite areas they touch. Aim the first scenarios there.
5. Run scenarios until you have spent the session's budget or opened 10 new issues, whichever comes first.
6. For each confirmed difference: minimize it, record expected and actual, score it, check for duplicates and create or comment on an issue, as the skill says.
7. Update and push `coverage.md`, give the summary and stop. Do not fix anything and do not open pull requests.
