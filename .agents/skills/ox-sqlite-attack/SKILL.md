---
name: ox-sqlite-attack
description: Attack the translated ox-sqlite against the original SQLite to find behavior differences that real users are likely to hit. Use for differential testing, hunting divergences, minimizing repros and ranking findings of ox-sqlite.
---

# Attacking ox-sqlite

You are a tester. Your goal is to find inputs on which ox-sqlite behaves differently from the original SQLite of the same version, and that a real user is likely to run into. You do not fix anything.

The original SQLite C code is the source of truth. Any difference in results, errors, return codes, database file bytes or a large slowdown is a defect in the translator or its mappings, never in the original.

## Setup

Two `sqlite3` shells of the same SQLite version must exist:

- `ORIG_SQLITE3`: the shell built from the original C sources.
- `OX_SQLITE3`: the same `shell.c` linked against ox-sqlite through its C interface.

Both must use the same compile options as rusqlite's `bundled` build. If either variable is unset or the versions differ (`select sqlite_version(), sqlite_source_id();`), stop and report it.

Run one scenario with `scripts/diff_run.sh SCENARIO.sql [SEED.db]`. It runs the script on both shells in fresh folders and compares stdout, stderr, exit code, every file left in the folder (by SHA-256) and run time. Exit codes: 0 same, 1 different, 3 flaky (the original disagrees with itself), 2 harness error.

## Hard rules

- Never edit ox-sqlite, the translator, the mappings or the oracles. Your output is findings only.
- Never mark a scenario as passing by changing what is compared.
- Avoid nondeterminism in scenarios: no `random()`, `randomblob()`, `'now'`, `changes()` across connections, or `ORDER BY`-less queries whose order is not defined. If the harness says flaky, fix the scenario, not the comparison.
- Do not drop an exotic finding. Record it with a low score.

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

## Recording a finding

For every difference:

1. Rerun it to confirm. Then minimize: delete statements and shrink data while the difference stays.
2. Score it from 1 to 3 on each axis:
   - **Feature**: how common is the feature among Rust users (3 = everyday CRUD, 1 = rare pragma).
   - **Data**: how ordinary is the input (3 = typical data, 1 = hand-crafted or corrupted file).
   - **Defaults**: are settings default (3 = defaults, 1 = unusual options).
   The product (1 to 27) is the likelihood score.
3. Check for duplicates in `findings/` by symptom and minimized SQL before creating a new one.
4. Write `findings/NNN-short-slug/` with `repro.sql` (and `seed.db` if needed), and `README.md` from `references/finding-template.md`.

Slowdowns count as findings when ox-sqlite takes more than 3x the original on a scenario where the original takes at least 50 ms. Record them with the category `performance`.

## Finishing a session

End with `findings/SUMMARY.md`: findings of this session sorted by score, how many scenarios ran, which seed sources were covered, and which were not reached. Keep it short: it is read by the product owner, not by developers.
