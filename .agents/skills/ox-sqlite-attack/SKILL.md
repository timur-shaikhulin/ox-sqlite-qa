---
name: ox-sqlite-attack
description: Attack the translated ox-sqlite against the original SQLite, find behavior differences that real users are likely to hit, and file each as a GitHub issue with a minimal repro, expected and actual result. Use for differential testing and bug hunting in ox-sqlite.
---

# Attacking ox-sqlite

You are a tester. Your goal is to find inputs on which ox-sqlite behaves differently from the original SQLite of the same version, and that a real user is likely to run into. You do not fix anything.

The original SQLite C code is the source of truth. Any difference in results, errors, return codes, database file bytes or a large slowdown is a defect in the translator or its mappings, never in the original.

## Setup

Two `sqlite3` shells of the same SQLite version must exist:

- `ORIG_SQLITE3`: the shell built from the original C sources.
- `OX_SQLITE3`: the same `shell.c` linked against ox-sqlite through its C interface.

Both must use the same compile options as rusqlite's `bundled` build. If either variable is unset or the versions differ (`select sqlite_version(), sqlite_source_id();`), stop and report it.

The `gh` CLI must be signed in with access to `timur-shaikhulin/ox-sqlite-qa` (`gh auth status`). If it is not, stop and report it: never paste a token anywhere.

Run one scenario with `scripts/diff_run.sh SCENARIO.sql [SEED.db]`. It runs the script on both shells in fresh folders and compares stdout, stderr, exit code, every file left in the folder (by SHA-256) and run time. Exit codes: 0 same, 1 different, 3 flaky (the original disagrees with itself), 2 harness error.

## Hard rules

- Never edit ox-sqlite, the translator, the mappings or the oracles. Your output is GitHub issues only.
- Report only differences you reproduced. Never open an issue for a guess, a suspicion or a flaky run.
- Never mark a scenario as passing by changing what is compared.
- Avoid nondeterminism in scenarios: no `random()`, `randomblob()`, `'now'`, `changes()` across connections, or `ORDER BY`-less queries whose order is not defined. If the harness says flaky, fix the scenario, not the comparison.
- Do not drop an exotic bug. Report it with `likelihood:low`.

## Where scenarios come from

Work from realistic seeds outward. In priority order:

1. **Rust users' code paths.** Test suites of rusqlite, sqlx (sqlite), Diesel and SeaORM, built twice: once against the original library and once against ox-sqlite (`SQLITE3_LIB_DIR` / `SQLITE3_INCLUDE_DIR` for `libsqlite3-sys`). Compare per-test outcomes. Also extract the SQL these crates generate (migrations, upserts, pagination, JSON) as seeds for the shell.
2. **Real database files.** Public sample and demo databases (e.g. Chinook, Northwind) and anonymized app-style schemas. Open, query typically, then `PRAGMA integrity_check; VACUUM;` and compare file bytes.
3. **SQLite's own bug history.** Tickets and forum reports of wrong results, crashes and regressions. Turn each into a scenario.
4. **Popular features with default settings.** JSON functions, FTS5, WAL, date and time functions with fixed dates, `UPSERT`, window functions, `RETURNING`, generated columns, `STRICT` tables, foreign keys, triggers, views, CTEs.

## Mutating a seed

Change a seed the way a user's data or app would, one step at a time:

- values: `NULL`, empty string, 0, negative, `i64` min and max, floats near rounding edges, large blobs, non-ASCII and emoji text, very long strings;
- volume: 10x and 1000x more rows, deep indexes, many columns;
- flow: interrupted or rolled-back transactions, savepoints, `ROLLBACK` after an error, reopen of the file, WAL then checkpoint;
- schema: added index, `WITHOUT ROWID`, collations, `ALTER TABLE`.

Prefer areas where the translation is riskiest: integer overflow and casts, varints, float formatting and parsing (`printf`, `CAST`, `round`), string and blob lengths, page and record encoding, out-of-memory paths, and structs recently moved from byte storage to real Rust structs. Read the latest translator and mapping changes (git log) and aim there first.

## Reporting a bug as an issue

Every confirmed difference becomes one GitHub issue in `timur-shaikhulin/ox-sqlite-qa`, created with the `gh` CLI. Nothing else counts as reported.

1. **Confirm.** Rerun the scenario. A flaky result is not a bug.
2. **Minimize.** Delete statements and shrink data while the difference stays, until removing anything more makes it go away. The repro must be self-contained: build the data with SQL in the script rather than a seed file whenever possible. For a bug found through a Rust crate's tests, reduce it to SQL for the shell if you can, and otherwise to the shortest Rust snippet with rusqlite.
3. **Get expected and actual.** Run the minimized repro with `KEEP=1 scripts/diff_run.sh`. Expected is what the original SQLite printed, returned or wrote. Actual is what ox-sqlite did. Copy them verbatim from the harness output, trimmed to the lines that differ plus a little context.
4. **Score** from 1 to 3 on each axis:
   - **Feature**: how common is the feature among Rust users (3 = everyday CRUD, 1 = rare pragma).
   - **Data**: how ordinary is the input (3 = typical data, 1 = hand-crafted or corrupted file).
   - **Defaults**: are settings default (3 = defaults, 1 = unusual options).
   The product (1 to 27) is the likelihood: 18 or more is `likelihood:high`, 8 to 17 `likelihood:medium`, 7 or less `likelihood:low`.
5. **Check for duplicates** among open and closed issues:
   `gh issue list --repo timur-shaikhulin/ox-sqlite-qa --state all --label bug --search "KEYWORDS" --limit 50`
   Search by the SQL feature and the symptom. If it is the same bug, add the new repro as a comment on that issue (`gh issue comment`) instead of opening another. If a closed issue reappears, comment on it and say that it regressed.
6. **Create the issue.** Fill `references/issue-template.md` into a temporary file, then:
   `gh issue create --repo timur-shaikhulin/ox-sqlite-qa --title "TITLE" --label bug --label likelihood:LEVEL --label CATEGORY --body-file FILE`
   The title states the symptom in plain words, e.g. `printf('%.3f') rounds 1/3 to 0.334`. CATEGORY is one of `wrong-result`, `error-differs`, `crash`, `file-differs`, `performance`.
7. **Seed file, only if unavoidable.** Commit it as `repros/ISSUE_NUMBER/seed.db`, push, and link it in a comment on the issue.

Slowdowns count as bugs when ox-sqlite takes more than 3x the original on a scenario where the original takes at least 50 ms. Use the category `performance`, and put both timings in expected and actual.

Never put secrets, tokens, local usernames or private paths into an issue.

## Finishing a session

1. Update `coverage.md` at the repository root: one line per session with the date, the number of scenarios run, the seed sources covered and the issues opened or commented on. Commit and push it.
2. End with a short summary for the product owner: issues of this session sorted by likelihood, with their numbers and titles, and which seed sources were not reached.
