# Realistic attack report

- Pull request: #10 (`checks/realistic-attack/run.sh`, dual-engine `api-diff`, `rusqlite-app`, and realistic SQL suites)
- Clean CI run: https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/50832139735
- Issue confirmation run: https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/50832663810
- SQLite version: `3.55.0` (`2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`)
- `ox-sqlite` commit: `012d0830245c456a8e5a2360ef899294aa03347d`
- Filed issues: #11 (`likelihood:high`, `panic`)

## Findings

| Issue | Severity / Labels | Summary |
|---|---|---|
| #11 | `bug`, `likelihood:high`, `panic` | Safe API wrappers (`ox-sqlite` `sqlite3_bind_blob`, `sqlite3_bind_text`, `sqlite3_prepare_v2`, `sqlite3_deserialize`, and `ox-rusqlite` `Connection::execute`) panic with `write through a null pointer` (`ox-sqlite/src/crt/mod.rs:521:9`) on allocation failure (60 MiB inputs on a fresh connection, or a 12 KiB serialized DB under `sqlite3_hard_heap_limit64(4096)`). Kept standalone repro at `checks/realistic-attack/repro_null_write_panic.sh`. |

## Refuted harness notes

- `sqlite3_aggregate_context(ctx, 0)` in `xFinal`: initial run `50828163682` panicked in our test harness (`b[..8]` on a 0-length slice). Refuted by a fresh agent: `ox-sqlite`'s rustdoc explicitly states the returned slice length is `nByte`, and its own tests pass `nByte = 8` (checking `nByte = 0` for `is_some()` first preserves exact zero-allocation 0-row semantics). Fixed in `api-diff`; full `callbacks` suite now matches original SQLite.
- `wal_pool_8threads` in initial run `50828163682`: harness called `tx.unchecked_transaction()` inside `conn.transaction()` instead of `tx.savepoint()`. Fixed to use `tx.savepoint()` / `sp.rollback()` / `sp.finish()`; now passes (`ic=ok rows=100`).

## Dual-engine `api-diff`

| Suite | Cases | Result |
|---|---:|---|
| `utf16` (`complete16`, `open16`, `prepare16_v2`, `bind_text16`, `column_text16`, `column_bytes16`, `create_collation16`, `create_function16`, `errmsg16`, embedded NUL, unpaired surrogate, BOM, odd byte length) | 4 | 4/4 `SAME` |
| `callbacks` (typed UDFs + custom error code 19, aggregate + 0-row aggregate, window function, collation, re-entrant `nested_cnt()`, recursive triggers, commit veto + rollback count, `update_hook`, `preupdate_hook`, authorizer `DENY`/`IGNORE`, `trace_v2`, `wal_hook`, `progress_handler` interrupt) | 1 | 1/1 `SAME` |
| `blob_io` (2 MiB overflow R/W, readonly error, `blob_reopen`, out-of-bounds read, invalidation abort) | 1 | 1/1 `SAME` |
| `serialize` (bidirectional cross-engine serialize/deserialize, expanded/normalized SQL, readonly error, resizeable 500-row growth) | 5 | 5/5 `SAME` |
| `session` (exact `changeset`, `patchset`, `invert`, `changegroup` bytes, bidirectional cross-apply, `ABORT`/`OMIT`/`REPLACE` conflicts) | 5 | 5/5 `SAME` |
| `math_edges` (28 math functions at IEEE-754 edge inputs, exact bit equality) | 377 exprs | `SAME` |
| `serialize_oom` (`deserialize_under_tight_heap_limit`, `deserialize_60mb_fresh_conn`, `bind_blob_60mb_fresh_conn`, `bind_text_60mb_fresh_conn`, `prepare_60mb_fresh_conn`) | 5 | 5/5 `PANIC` -> filed as #11 |

## `ox-rusqlite` app suite (`bundled-full`, `session`, `preupdate_hook`)

| Probe | Result | Detail |
|---|---|---|
| `wal_pool_8threads` | `PASS` | `ic=ok rows=100` (4 writers with savepoint rollback + 4 readers) |
| `interrupt_cross_thread` | `PASS` | `SQLITE_INTERRUPT` |
| `prepare_cached_schema_churn` | `PASS` | `v1=2 v2=2` |
| `type_conversions_full` | `PASS` | `chrono`, `uuid`, `serde_json`, `url`, `i128_blob`, `jiff`, `time`, `None` |
| `vtab_series_array_csv` | `PASS` | `series=55 array=60 csv=3` |
| `callbacks_blob_backup_session` | `PASS` | `v=60 w=10 upd=5 pre=2 rb=1 dst2=2 app=2 rev=0` |
| `large_blob_60mb_insert` | `FAIL` | `insert_60mb=PANIC` -> filed as #11 |
| `deserialize_60mb_readonly` | `FAIL` | `deser_60mb=PANIC` -> filed as #11 |

## Realistic SQL application suites

| Suite | Result |
|---|---|
| `chinook_like` (FKs, `WITHOUT ROWID`, FTS5 content-sync triggers, UPSERT + `RETURNING`, CTE + window, JSON, savepoint rollback, `VACUUM`, SHA-256 + cross-check) | `SAME` |
| `northwind_like` (`STRICT`, generated `STORED`/`VIRTUAL` columns, `ALTER TABLE RENAME COLUMN`, deferred FKs, update triggers, `ON DELETE CASCADE`, `VACUUM`, SHA-256 + cross-check) | `SAME` |
| `sqlite_regressions_pack` (12 targeted SQL edge cases incl. `LEFT JOIN` pushdown, expression index + `NOCASE`, `WITHOUT ROWID` UPSERT, `RANGE`/`GROUPS`/`EXCLUDE` windows, `MATERIALIZED` CTE, JSONB, FTS5 bm25/highlight/snippet, RTREE, i64/float edges, correlated `HAVING` + `FILTER`, compound NULL set ops, conflict resolution) | `SAME` |

## Remaining gaps

- External ecosystem crates' full test suites (`rusqlite`, `sqlx`, `Diesel`, `SeaORM`) and large real-world database files are not yet wired into CI and can be added as follow-up PRs.
