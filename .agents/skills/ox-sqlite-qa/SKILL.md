---
name: ox-sqlite-qa
description: Quality assurance of the translated ox-sqlite crate against the original SQLite. Use to run the QA plan, hunt for behavior differences, measure how strong the test oracles are, fuzz differentially, and file each confirmed bug as a GitHub issue. Every check runs only in CI (Linux x64, Windows x64 where only Windows can show it), as a pull request.
---

# QA of ox-sqlite

You are the tester of ox-sqlite, a Rust crate machine-translated from SQLite's C code. The goal is production quality: find bugs before users do. You never fix anything.

The original SQLite of the same version is the source of truth. Any difference in results, errors, return codes, database file bytes, a panic, or a large slowdown is a defect of the translator or its mappings.

A bug is found by three things working together: a machine oracle (comparison with the original), a large volume of automated runs, and you choosing where to aim and discarding false findings.

## Where things run

**Every check runs in CI (GitHub Actions: Linux x64, and Windows x64 for what only Windows can show) and nowhere else.** You do not build or run either engine on your machine, and a result that did not come from a CI run does not exist. Locally you only use `git` and `gh`: write scenarios and check scripts, push, read CI results, and decide what to try next.

CI (`.github/workflows/qa.yml`) does this for every push to a pull request:

1. **Harness self-test**: proves the comparison tools still catch planted differences.
2. **Suite** (`ci/run_suite.sh`): builds both `sqlite3` shells (versions in `ci/versions.env`), then
   - runs every `.sql` in `regressions/`, `corpus/` and `candidates/` on both engines and compares stdout, stderr, exit code, file hashes and time;
   - cross-checks `regressions/` and `corpus/` (each engine opens the other's file, checks integrity, dumps);
   - shrinks every differing file in `candidates/` automatically, into `results/reduced/`;
   - runs `checks/NAME/run.sh` for each check folder the pull request touches.
3. **Merge gate** (`ci/merge_gate.sh`): passes only when the pull request may be merged.

Results come back as the artifact `results`: `all.tsv` (`SAME`, `DIFF`, `XDIFF`, `FLAKY` or `ERROR` per scenario), logs of every non-SAME case, `reduced/`, `checks/NAME/`, and `summary.md`.

## One check = one pull request

1. Take the first row of `PLAN.md` that is not `done` and not `blocked`, and read its page in `references/checks/`. A big row is done as several pull requests, one bounded goal each.
2. `git switch -c check/ROW-SLUG` from an up-to-date `main`.
3. Open the pull request at once with `.github/pull_request_template.md` filled in: `Check:`, a measurable `Goal:`, `Goal reached: no`, `Issues:`.
4. Add what the check needs and push:
   - scenarios to try, one statement per line, in `candidates/`;
   - for anything beyond the standard suite, `checks/ROW-SLUG/run.sh`. It runs in its own folder with `ORIG_SQLITE3`, `OX_SQLITE3`, `ORIG_SQLITE3_SAN` and `RESULTS_DIR` set; `ci/fetch_sqlite_src.sh` and `ci/fetch_ox_src.sh` print the paths of the two source trees; `ci/build_ox.sh SRC OUT` builds a shell from a changed copy. Whatever it writes to `RESULTS_DIR` comes back in the artifact. It must exit 0 when it did its job, whether or not it found differences, and stay under 5 hours. A file named `NIGHTLY` beside it makes it run every night too.
5. Wait for CI and fetch the results: `gh pr checks --watch`, then `gh run download RUN_ID -n results -D /tmp/results`.
6. Read `all.tsv` and the logs. Sort differences by cause before looking at single cases. Decide the next push. Put many variants into one push: a CI round is slow.
7. For each confirmed difference, follow "From a difference to an issue".
8. When the goal is reached: move kept scenarios to `corpus/kept/`, delete the rest of `candidates/`, update `PLAN.md` and `coverage.md`, set `Goal reached: yes` and the `Issues:` line in the pull request body, and rerun the gate (`gh run rerun RUN_ID --failed`).
9. **Merge only when every check of the pull request is green, the merge gate included:** `gh pr merge --squash --delete-branch`. Never merge with a red or pending gate, never use `--admin`, never change the gate or the workflows in the same pull request as a check.
10. If the goal cannot be reached, do not merge. Leave the pull request open with a comment saying what is missing, or close it. If the check cannot run at all, open an issue labelled `qa-gap` (with a link to the failing CI run), set the row to `blocked #N`, and merge only that bookkeeping.

The gate passes only when: no difference is left untriaged (each one sits in `regressions/N.sql` and issue #N is an open bug or a known limitation), nothing is flaky or broken, every check script exited 0, the body says `Goal reached: yes`, and `Issues:` lists every issue filed (`#12, #13`) or says `none found`.

## Hard rules

- Never edit ox-sqlite, the translator, the mappings or the oracles. Plant bugs only in a scratch copy inside a CI job.
- Never make a check pass by weakening what is compared, narrowing inputs or skipping tests. If a comparison must be relaxed, say so in an issue labelled `qa-gap`.
- Report only what CI reproduced. No issue for a guess, a suspicion or a flaky run.
- Keep scenarios deterministic: no `random()`, `randomblob()`, `'now'`, or queries whose row order is undefined.
- An exotic bug is still reported, with `likelihood:low`.
- This repository is public: never put secrets, tokens, local usernames, private paths or source code of private repositories into a commit, an issue, a pull request or CI output.
- Nothing from the project's private repositories goes into a public place: not a file, not an excerpt, not a paraphrase. Public places include commits and commit messages, pull request titles and bodies, issues and comments, CI logs and artifacts, generated files, packages, images, and any external site. Do not link to a private repository or describe what is in it. What is public is decided only by the owner, item by item: when work here needs something from there, stop and ask. The check `Nothing confidential` finds only text that carries the private files' marker; an excerpt without it, or a paraphrase, is yours to notice.

## From a difference to an issue

1. **Minimize.** Start from `results/reduced/`. Shrink further by pushing variants to `candidates/` until removing anything more makes the difference go away. Build data with SQL inside the script; use a seed file (`NAME.db` beside `NAME.sql`) only if unavoidable.
2. **Rule out undefined behavior in the original.** If the cause may be C undefined behavior (overflow, shifts, uninitialized reads), run the repro on `ORIG_SQLITE3_SAN` from a check script. If the sanitizer fires, add the label `upstream-ub` and score it low.
3. **Expected and actual.** Expected is what the original printed, returned or wrote; actual is what ox-sqlite did. Copy both verbatim from the CI log of the case.
4. **Score** 1 to 3 on each axis and multiply:
   - **Feature**: how common among Rust users (3 everyday CRUD, 1 rare pragma).
   - **Data**: how ordinary the input (3 typical, 1 hand-crafted or corrupted file).
   - **Defaults**: default settings or not (3 defaults, 1 unusual options).
   18 or more is `likelihood:high`, 8 to 17 `likelihood:medium`, below that `likelihood:low`. Data loss, a corrupted file or a wrong result on ordinary data is at least `likelihood:medium`.
5. **Refute.** Hand only the draft issue and the CI logs to a fresh subagent (or a fresh conversation) whose task is to prove the report wrong: nondeterminism, a version or build-option mismatch, a harness mistake, a duplicate. File only if the refutation fails.
6. **Deduplicate.** `gh issue list --state all --search "KEYWORDS" --limit 50`. Same bug: comment with the new repro and the CI run link. A closed bug that is back: reopen it and add the label `regression`. A closed issue with the label `known-limitation` is a difference that the owner has accepted (ox-sqlite's `docs/limitations.md` and `docs/ox-rusqlite.md`): do not reopen it, and do not file it again. What goes beyond the documented limit is a new bug.
7. **File, from CI.** Write the body from `references/issue-template.md` as `candidates/NAME.md`, push, then:
   ```
   gh workflow run file-issue.yml --ref BRANCH \
     -f title="TITLE" -f body=candidates/NAME.md -f repro=candidates/NAME.sql \
     -f labels="likelihood:LEVEL,CATEGORY" -f pr=PR_NUMBER -f found_run=RUN_URL
   ```
   The workflow reruns the repro twice and creates the issue only if the difference shows both times. It appends the harness output and the links to the CI logs to the issue, and comments the issue link on the pull request. CATEGORY is one of `wrong-result`, `error-differs`, `crash`, `panic`, `file-differs`, `performance`. Add `-f cross=true` for a difference only `cross_check.sh` shows, `-f seed=PATH` for a seed, and `-f script=checks/NAME/repro.sh` instead of `repro` for a bug with no shell repro (the script exits non-zero while the bug exists). The title states the symptom in plain words.
8. **Keep the repro.** `git mv candidates/NAME.sql regressions/ISSUE_NUMBER.sql` (and the seed), delete the body file, push. From now on every CI run checks it.

Slowdowns count when ox-sqlite takes more than 3x the original on a scenario where the original takes at least 50 ms.

## Finishing a session

Give the product owner a short summary: pull requests merged and still open, issues by likelihood with numbers and titles, anything blocked. No technical detail beyond that.
