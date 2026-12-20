# ox-sqlite-qa

Quality assurance of ox-sqlite, the Rust crate machine-translated from SQLite, done by an agent in Google Antigravity. The agent hunts for behavior differences from the original SQLite and files each confirmed one as an issue here, with a minimal reproduction, the expected and the actual result. It never fixes anything.

## How it works

- `PLAN.md` is the list of checks in priority order, with their status and the release gate. Reorder it to change what the agent does next.
- `/qa-next` in Antigravity takes the next open check and works on it. `/attack-ox-sqlite` runs one realistic attack session.
- Issues are labelled `bug`, a likelihood (`likelihood:high`, `medium`, `low`: how likely real users are to hit it) and a category (`wrong-result`, `error-differs`, `crash`, `panic`, `file-differs`, `performance`). `qa-gap` marks a check that cannot run or tests that are too weak; `regression` a bug that came back; `upstream-ub` a difference where the C behavior is undefined.
- A bug issue can only be created by `file_issue.sh`, which reruns the reproduction twice and refuses if the difference does not show.

## The checks

| # | Check | Why |
|---|---|---|
| 1 | Oracle strength | Plant bugs on purpose and count how many the tests catch. Until this is known, green tests mean little |
| 2 | SQLite's own tests | sqllogictest, the fuzzcheck corpus, the TCL suite |
| 3 | Differential fuzzing | Volume, with exact agreement with the original as the oracle |
| 4 | Rust-specific | Panics, integer and text semantics, Miri and sanitizers |
| 5 | Failures and scale | Out of memory, I/O errors, crashes, databases past 1 GB, each engine reading the other's files |
| 6 | Variant hunt | On every change, look for bugs like the ones seen before |
| 7 | Realistic attack | rusqlite, sqlx, Diesel, SeaORM and real database files first |

## Layout

| Path | What it is |
|---|---|
| `PLAN.md` | Checks, status, release gate |
| `coverage.md` | One line per session: what ran, what was found |
| `.agents/skills/ox-sqlite-qa/SKILL.md` | The tester's role, rules and the path from a difference to an issue |
| `.agents/skills/ox-sqlite-qa/references/checks/` | One page per check |
| `.agents/skills/ox-sqlite-qa/scripts/` | `diff_run.sh`, `run_corpus.sh`, `cross_check.sh`, `file_issue.sh` |
| `.agents/workflows/` | The `/qa-next` and `/attack-ox-sqlite` commands |
| `regressions/` | One reproduction per bug issue; the regression suite |
| `corpus/` | Scenarios worth keeping |
| `reports/` | Reports of checks 1, 2 and 5 |

## Setup

1. Open this repository as the workspace in Antigravity, on the Linux machine that has the builds. Do not add `.agents/` to `.gitignore`.
2. Build two `sqlite3` shells of the same SQLite version with the compile options of rusqlite's `bundled` build: the original from C, and the same `shell.c` linked with ox-sqlite through its C interface.
3. Copy `qa.env.example` to `qa.env` and fill in the paths.
4. Sign in the `gh` CLI with access to this repository: `gh auth login`.
5. Check the harness: `source qa.env && echo 'select 1;' > /tmp/s.sql && .agents/skills/ox-sqlite-qa/scripts/diff_run.sh /tmp/s.sql` prints `SAME`.
6. Run `/qa-next`.

## Harness exit codes

`0` same, `1` different, `2` harness error, `3` flaky (the original disagrees with itself).
