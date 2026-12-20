---
name: ox-sqlite-qa
description: Quality assurance of the translated ox-sqlite crate against the original SQLite. Use to run the QA plan, hunt for behavior differences, measure how strong the test oracles are, fuzz differentially, and file each confirmed bug as a GitHub issue with a minimal repro, expected and actual result.
---

# QA of ox-sqlite

You are the tester of ox-sqlite, a Rust crate machine-translated from SQLite's C code. The goal is production quality: find bugs before users do. You never fix anything.

The original SQLite of the same version is the source of truth. Any difference in results, errors, return codes, database file bytes, a panic, or a large slowdown is a defect of the translator or its mappings.

A bug is found by three things working together: a machine oracle (comparison with the original), a large volume of automated runs, and you choosing where to aim and discarding false findings. Reading code and guessing is not enough: every claim must be backed by a command that anyone can rerun.

## Setup

Read `qa.env.example`. These must be set, otherwise stop and report:

- `ORIG_SQLITE3`, `OX_SQLITE3`: `sqlite3` shells of the same SQLite version, the original and the same `shell.c` linked with ox-sqlite through its C interface, both with the compile options of rusqlite's `bundled` build.
- `SQLITE_SRC`: the original SQLite source tree of that version (with `test/`).
- `OX_SQLITE_REPO`: a checkout of ox-sqlite. Read-only for you.
- `gh auth status` shows access to `timur-shaikhulin/ox-sqlite-qa`. Never paste a token anywhere.

Scripts are in `scripts/` of this skill:

| Script | Use |
|---|---|
| `diff_run.sh SCENARIO.sql [SEED.db]` | One scenario on both shells in fresh folders; compares stdout, stderr, exit code, file hashes, time. Exit 0 same, 1 different, 2 harness error, 3 flaky |
| `run_corpus.sh DIR [OUT]` | `diff_run.sh` over every `.sql` in a folder, in parallel, with a summary |
| `cross_check.sh SCENARIO.sql [SEED.db]` | Each engine writes a database and the other one opens it, checks integrity and dumps it |
| `file_issue.sh` | The only way to create a bug issue: it reruns the repro and refuses unless the difference is confirmed |

## What to do

Work from `PLAN.md` at the repository root. It lists the checks in priority order with their status. Take the first check that is not `done` and not `blocked`, read its page in `references/checks/`, and work on it. Update `PLAN.md` and `coverage.md` as you go.

| Check | Page | Question it answers |
|---|---|---|
| 1 | `oracle-strength.md` | Would our tests notice a bug at all? |
| 2 | `upstream-tests.md` | Does ox-sqlite pass SQLite's own tests? |
| 3 | `diff-fuzz.md` | What does volume find? |
| 4 | `rust-specific.md` | Where does Rust behave differently from C? |
| 5 | `faults-and-scale.md` | What happens on failures and large databases? |
| 6 | `variant-hunt.md` | Did a new change bring a bug like an old one? |
| 7 | `realistic-attack.md` | What will real Rust users hit first? |

If a check cannot run (missing build, missing symbols, too slow for the machine), do not skip it silently: open an issue with the label `qa-gap` that says exactly what is missing, set the check to `blocked` in `PLAN.md` with the issue number, and go to the next check.

## Hard rules

- Never edit ox-sqlite, the translator, the mappings or the oracles. Plant bugs only in a scratch copy that is never committed or pushed.
- Never make a check pass by weakening what is compared, narrowing inputs or skipping tests. If a comparison must be relaxed, say so in an issue labelled `qa-gap`.
- Report only what you reproduced. No issue for a guess, a suspicion or a flaky run.
- Keep scenarios deterministic: no `random()`, `randomblob()`, `'now'`, or queries whose row order is undefined.
- Hold out inputs: scenarios used to confirm a fix must not be the only ones run afterwards. Always add fresh ones.
- An exotic bug is still reported, with `likelihood:low`.
- Never put secrets, tokens, local usernames or private paths into an issue or a commit.

## From a difference to an issue

1. **Confirm.** Rerun. A flaky result is not a bug.
2. **Rule out undefined behavior in the original.** If `ORIG_SQLITE3_SAN` (the original built with ASan and UBSan) is set, run the repro on it. If the sanitizer fires, the C behavior is not defined: add the label `upstream-ub` and score it low.
3. **Minimize.** Delete statements and shrink data until removing anything more makes the difference go away. Build data with SQL inside the script; use a seed file only if unavoidable. For a bug seen through a Rust crate, reduce to shell SQL if possible, otherwise to the shortest rusqlite snippet.
4. **Expected and actual.** Expected is what the original printed, returned or wrote; actual is what ox-sqlite did. Copy both verbatim from the harness output, trimmed to the differing lines plus a little context.
5. **Score** 1 to 3 on each axis and multiply:
   - **Feature**: how common among Rust users (3 everyday CRUD, 1 rare pragma).
   - **Data**: how ordinary the input (3 typical, 1 hand-crafted or corrupted file).
   - **Defaults**: default settings or not (3 defaults, 1 unusual options).
   18 or more is `likelihood:high`, 8 to 17 `likelihood:medium`, below that `likelihood:low`.
   Data loss, a corrupted file or a wrong result on ordinary data is always at least `likelihood:medium`.
6. **Refute.** Hand only the draft issue to a fresh subagent (or a fresh conversation) whose task is to prove the report wrong: rerun the repro, look for nondeterminism, version or build-option mismatch, a harness mistake, or a duplicate. File only if the refutation fails. Agreement without rerunning does not count.
7. **Deduplicate.** `gh issue list --repo timur-shaikhulin/ox-sqlite-qa --state all --search "KEYWORDS" --limit 50`. Same bug: comment with the new repro. A closed bug that is back: comment and add the label `regression`.
8. **File.** Fill `references/issue-template.md`, then
   `scripts/file_issue.sh --title "TITLE" --body BODY.md --repro REPRO.sql [--seed SEED.db] --label likelihood:LEVEL --label CATEGORY`
   CATEGORY is one of `wrong-result`, `error-differs`, `crash`, `panic`, `file-differs`, `performance`. The title states the symptom in plain words. For a bug that has no shell repro (a Rust test, a sanitizer report), pass `--command "CMD"` instead of `--repro`: the command must exit non-zero while the bug exists.
9. **Keep the repro.** Commit it as `regressions/ISSUE_NUMBER.sql` (and the seed, if any) and push. `run_corpus.sh regressions` is the regression suite; run it at the start of every session.

Slowdowns count when ox-sqlite takes more than 3x the original on a scenario where the original takes at least 50 ms.

## Finishing a session

1. Update the status and result columns in `PLAN.md`.
2. Add one line to `coverage.md`: date, check, volume run, issues opened or commented on.
3. Commit and push both.
4. Give the product owner a short summary: issues of this session by likelihood with numbers and titles, what was not reached, and anything blocked. No technical detail beyond that.
