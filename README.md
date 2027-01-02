<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/ox-sqlite-qa-lockup-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/ox-sqlite-qa-lockup-light.svg">
  <img alt="ox-sqlite-qa" src="assets/ox-sqlite-qa-lockup-light.svg" width="300">
</picture>

Quality assurance of ox-sqlite, the Rust crate machine-translated from SQLite. An agent (Google Antigravity) hunts for behavior differences from the original SQLite and files each confirmed one as an issue here, with a minimal reproduction, the expected and the actual result, and links to the CI logs. It never fixes anything.

## How it works

- **Every check runs in CI** (GitHub Actions: Linux x64, and Windows x64 for what only Windows can show) and nowhere else. The agent only writes scenarios and check scripts, pushes them, and reads the results.
- **One check = one pull request**, with a measurable goal. The agent merges it only when the goal is reached, every finding is filed as an issue, and the merge gate is green.
- **A bug issue is created only by the `File issue` workflow**, which reruns the reproduction twice in CI and refuses if the difference does not show both times.
- `PLAN.md` lists the checks in priority order with their status, and the release gate. Reorder it to change what the agent does next.
- In Antigravity, `/qa-next` takes the next open check; `/attack-ox-sqlite` runs one realistic attack.

## Labels

`bug` with a likelihood (`likelihood:high`, `medium`, `low`: how likely real users are to hit it) and a category (`wrong-result`, `error-differs`, `crash`, `panic`, `file-differs`, `performance`). `qa-gap`: a check cannot run or the tests are too weak. `regression`: a fixed bug is back. `upstream-ub`: the C behavior is undefined on that input. `known-limitation`: the owner has accepted the difference; the issue is closed, its reproduction may go on to differ, and it is not reopened.

## The checks

| # | Check | Why |
|---|---|---|
| 0 | CI builds both engines | Nothing else can run before this |
| 1 | Oracle strength | Plant bugs on purpose and count how many the tests catch. Until this is known, green tests mean little |
| 2 | SQLite's own tests | sqllogictest, the fuzzcheck corpus, the TCL suite |
| 3 | Differential fuzzing | Volume, with exact agreement with the original as the oracle |
| 4 | Rust-specific | Panics, integer and text semantics, Miri and sanitizers |
| 5 | Failures and scale | Out of memory, I/O errors, crashes, databases past 1 GB, each engine reading the other's files |
| 6 | Variant hunt | On every change, look for bugs like the ones seen before |
| 7 | Realistic attack | rusqlite, sqlx, Diesel, SeaORM and real database files first |

## What CI does on every push

1. **Harness self-test** (`ci/selftest.sh`): the comparison tools must catch differences planted by fake engines. Needs no secrets.
2. **Suite** (`ci/run_suite.sh`): builds the original SQLite C engine and `ox-sqlite` through the shared dual-backend Rust driver (`ci/qa-shell/`) with multi-tier GitHub Actions caching (`sqlite-orig`, `cargo-registry`, and `qa-shell`), runs every scenario in `regressions/`, `corpus/` and `candidates/` on both, cross-checks the database files, shrinks differing candidates, and runs the check scripts the pull request touches. Results are in the job summary and the `results` artifact.
   A heavy check is split over runners: each line of `checks/NAME/SHARDS` gets a runner of its own (`ci/run_shard.sh`), and `ci/collect_shards.sh` puts the results together. A part without a result counts as failed.
3. **Merge gate** (`ci/merge_gate.sh`): fails while any difference is untriaged, anything is flaky, a check script failed, the pull request does not say `Goal reached: yes`, or its `Issues:` line is missing or wrong.

It also runs every night on `main`, with the check scripts marked `NIGHTLY`. The last job of such a full run on `main`, by schedule or started by hand, is **`Checked COMMIT`** (`ci/verdict.sh`), named after the ox-sqlite commit it tested. After a push, which leaves out the checks marked `not on push`, and on other branches it is `Checked in part COMMIT`. It passes only when every difference is a known bug. A run of ox-sqlite's `main` also closes a bug whose reproductions all give SQLite's result (not one labelled `performance`: a time near the limit differs from run to run, so who measured the fix closes it), and reopens one that came back. A release of ox-sqlite needs this job on the commit it releases (`gh workflow run qa.yml -f ox_ref=COMMIT` starts it).

## Layout

| Path | What it is |
|---|---|
| `PLAN.md` | Checks, status, release gate |
| `coverage.md` | One line per merged check: what ran, what was found |
| `.agents/skills/ox-sqlite-qa/` | The tester's role and rules (`SKILL.md`), one page per check, the comparison scripts |
| `.agents/workflows/` | The `/qa-next` and `/attack-ox-sqlite` commands for Antigravity |
| `.github/workflows/` | `qa.yml` (suite and merge gate), `file-issue.yml` (confirm and file a bug), `confidential.yml` (nothing from the project's private repositories is here) |
| `ci/` | Build scripts, versions, suite, merge gate, the verdict outside pull requests, self-test |
| `candidates/` | Scenarios an open pull request is trying |
| `regressions/` | One reproduction per bug issue, named by issue number |
| `corpus/` | Scenarios worth keeping |
| `checks/` | Check scripts that need more than the standard suite |
| `reports/` | Reports of checks 1, 2 and 5 |

## CI setup (once, by the repository owner)

1. **Actions variable** `OX_SQLITE_REPO`: `owner/name` of the ox-sqlite repository (Settings → Secrets and variables → Actions → Variables).
2. **Actions secret** `OX_SQLITE_TOKEN`: a fine-grained token with read-only "Contents" access to that one repository. Not needed once ox-sqlite is public.
3. **Branch protection** on `main`: require a pull request and the status checks `Harness self-test`, `Suite` and `Merge gate`. This is what makes the merge rule impossible to skip.
4. `ci/versions.env`: nothing to keep in step by hand. The SQLite version is read from ox-sqlite's own input, `oxlift.toml`, at the commit under test, and the crate directory (`OX_CRATE_DIR`) follows its layout; it is built with `ci/qa-shell/`. `ci/sqlite-flags.txt`: the compile options it was translated with. Getting these right is check 0.
5. In Antigravity: open this repository as the workspace, sign in `gh` (`gh auth login`), run `/qa-next`. Do not add `.agents/` to `.gitignore`.

This repository is public: issues, reports, pull requests and CI logs are visible to everyone. Nothing from a private repository may be copied into them.
