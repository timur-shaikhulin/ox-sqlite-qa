# Check 6: variant hunt on every change

**Question:** did a new change bring a bug like one we have seen? This is where an agent beats a fuzzer: published cases of AI agents finding real bugs in SQLite and elsewhere came from reading recent commits and past fixes and looking for the same mistake in another place.

## Triggers

Run this for every new upstream SQLite version, every change of the translator or mappings, and every regenerated ox-sqlite.

## Method

1. **Read what changed.** `git log` and the diff of `OX_SQLITE_REPO` since the commit recorded in `coverage.md`; the SQLite release notes and the diff of `SQLITE_SRC` between versions.
2. **Read what broke before.** Every closed and open issue in this repository. For each, name the mistake in one line (for example "narrowing cast before the comparison", "length taken in characters, used as bytes").
3. **Look for the same mistake elsewhere.** Search the translated code for other places with the same pattern, starting in the changed files. For each candidate, write a scenario that would show the difference and run it. Most candidates are fine: discard them without a report.
4. **Aim at the new code.** For each changed SQLite function, write scenarios that reach it through SQL: normal use, each branch, boundary values.
5. **Check upstream fixes.** When an SQLite release fixes a bug, the fix's own test case must behave the same on both engines.

Record the last examined commits of each repository in `coverage.md` so the next session starts from there.
