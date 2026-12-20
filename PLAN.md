# QA plan for ox-sqlite

The agent works through this list from the top: it takes the first check that is not `done` and not `blocked`, follows its page in `.agents/skills/ox-sqlite-qa/references/checks/`, and updates this table. The product owner may reorder rows or set a status by hand.

Status values: `todo`, `in progress`, `done`, `blocked #N` (N is the `qa-gap` issue), `continuous` (never finishes; run when nothing above it is open).

| # | Check | Page | Status | Last run | Result |
|---|---|---|---|---|---|
| 0 | Setup: both shells build, same version, harness says SAME on `select 1;`, `gh` signed in | SKILL.md | todo | | |
| 1 | Oracle strength: plant 100+ bugs, count how many the tests catch | oracle-strength.md | todo | | |
| 2a | SQLite's tests: sqllogictest | upstream-tests.md | todo | | |
| 2b | SQLite's tests: fuzzcheck corpus | upstream-tests.md | todo | | |
| 2c | SQLite's tests: TCL suite | upstream-tests.md | todo | | |
| 4 | Rust-specific: panics, integer and text semantics, Miri and sanitizers | rust-specific.md | todo | | |
| 7 | Realistic attack: rusqlite, sqlx, Diesel, SeaORM, real database files | realistic-attack.md | todo | | |
| 5 | Failures and scale: cross-check, past 1 GB, out of memory, I/O errors, crash | faults-and-scale.md | todo | | |
| 6 | Variant hunt on every change of SQLite, the translator or the mappings | variant-hunt.md | continuous | | |
| 3 | Differential fuzzing | diff-fuzz.md | continuous | | |

## Release gate

Do not call a release ready while any of these is false:

- [ ] Check 1 was run on this version and every module's catch rate is 80% or more.
- [ ] Checks 2a and 2b pass with no failure that the original does not have.
- [ ] No open issue labelled `likelihood:high`, and none labelled `crash`, `panic` or `file-differs` with `likelihood:medium`.
- [ ] The regression suite (`regressions/`) is all SAME.
- [ ] Every `blocked` row and every open `qa-gap` issue is listed in the release notes as not verified.
