---
description: Run one attack session on ox-sqlite against the original SQLite and report ranked findings
---

1. Use the `ox-sqlite-attack` skill and follow it exactly.
2. Check that `ORIG_SQLITE3` and `OX_SQLITE3` are set, run the same SQLite version, and that `scripts/diff_run.sh` gives SAME on `select 1;`. If not, stop and report.
3. Read `findings/SUMMARY.md` from earlier sessions, if any, and pick the seed sources that were not reached last time.
4. Read the latest commits of the translator, the mappings and ox-sqlite, and note which SQLite areas they touch. Aim the first scenarios there.
5. Run scenarios until you have spent the session's budget or found 10 new findings, whichever comes first.
6. Minimize, score and record each finding as the skill says, without duplicates.
7. Write `findings/SUMMARY.md` and stop. Do not fix anything and do not open pull requests.
