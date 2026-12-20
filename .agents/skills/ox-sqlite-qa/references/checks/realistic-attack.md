# Check 7: what real Rust users hit first

> Everything on this page runs in CI on Linux x64, from `checks/NAME/run.sh` of the check's pull request (see SKILL.md). Nothing here is run on your machine. One pull request covers one bounded part of this page; long jobs are split so each stays under 5 hours.

**Question:** which bugs will the first users run into? Work from realistic use outward, in this order.

1. **Rust users' code paths.** The test suites of rusqlite, sqlx (sqlite), Diesel and SeaORM, built against the original library and against ox-sqlite (`SQLITE3_LIB_DIR` and `SQLITE3_INCLUDE_DIR` for `libsqlite3-sys`). Compare outcomes test by test. Also collect the SQL these crates generate (migrations, upserts, pagination, JSON) as seeds.
2. **Real database files.** Public sample databases (Chinook, Northwind and similar) and app-style schemas. Open, query the usual way, then `PRAGMA integrity_check; VACUUM;` and compare file bytes.
3. **SQLite's bug history.** Tickets and forum reports of wrong results, crashes and regressions, each turned into a scenario.
4. **Popular features, default settings.** JSON, FTS5, WAL, dates with fixed inputs, `UPSERT`, window functions, `RETURNING`, generated columns, `STRICT` tables, foreign keys, triggers, views, CTEs.
5. **Reports from users.** Every issue or message from an ox-sqlite user becomes a seed, and its neighborhood is searched.

## Mutating a seed

One step at a time, the way a user's data or app would change it:

- values: `NULL`, empty string, 0, negative, `i64` min and max, floats near rounding edges, large blobs, non-ASCII and emoji text, very long strings;
- volume: 10x and 1000x more rows, deep indexes, many columns;
- flow: rolled-back transactions, savepoints, `ROLLBACK` after an error, reopening the file, WAL then checkpoint;
- schema: an added index, `WITHOUT ROWID`, collations, `ALTER TABLE`.

Stop after 10 new issues or when the session's budget is spent.
