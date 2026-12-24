**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 1 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared every line below with the CI results, checked which calls wait in rusqlite's and in ox-rusqlite's code, checked that both builds have the feature, and looked for a documented limit and for the same case in #142. The bug stood.

## Minimal reproduction

With the feature `unlock_notify`, a `prepare` and a step wait when another connection of a shared cache has locked the table. Other calls do not wait in rusqlite: they return `SQLITE_LOCKED_SHAREDCACHE`. In ox-rusqlite `blob_open` and `table_exists` wait too. If the other connection belongs to the same thread, the call hangs: no result in 8 seconds, and by the code it never returns.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// Cargo.toml: features = ["unlock_notify", "blob"]
let uri = "file:waits?mode=memory&cache=shared"; // flags: default | URI | SHARED_CACHE
let w = Connection::open_with_flags(uri, flags)?;
w.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t VALUES(1,'a'),(2,'b'),(3,'c')")?;
let c = Connection::open_with_flags(uri, flags)?;
c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
w.execute_batch("BEGIN IMMEDIATE; INSERT INTO t(x) VALUES('w')")?;

c.blob_open("main", "t", "x", 1, true)   // an error, or no return?
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

The other cases:

| Case | What is different |
| --- | --- |
| `unlock_blob_open_released` | `w` is in another thread, which runs `COMMIT` after 400 ms |
| `unlock_fresh_table_exists` | `w` has also run `CREATE TABLE u(x)`, and `c.table_exists(Some("main"), "t")` is the first use of `c` |
| `unlock_fresh_table_exists_released` | the same, with the `COMMIT` after 400 ms |

Kept as `checks/6-variant-hunt-5/repro/unlock-notify-blob-open-hangs.sh`; it runs the four cases of the check's probe.

## Expected (original SQLite)

Each line is a case and its value: the result of the call, of `w`'s `COMMIT`, and the number of rows.

```
unlock_blob_open	err(DatabaseLocked,262) commit=ok rows=4
unlock_blob_open_released	err(DatabaseLocked,262) commit=ok rows=4
unlock_fresh_table_exists	err(DatabaseLocked,262) commit=ok rows=4
unlock_fresh_table_exists_released	err(DatabaseLocked,262) commit=ok rows=4
```

## Actual (ox-sqlite)

```
unlock_blob_open	exit=124 no result in 8 s
unlock_blob_open_released	ok commit=ok rows=4
unlock_fresh_table_exists	exit=124 no result in 8 s
unlock_fresh_table_exists_released	true commit=ok rows=4
```

- In the same thread the call gave no result in 8 seconds, in both runs; then the probe stops the process (`exit=124`). That it would never return is from the code: the wait has no time limit, and the only thread that could end the other transaction is the one that waits.
- With the lock given up after 400 ms, the call waits and succeeds, where rusqlite returns the error.

A `SELECT` (`unlock_select_released`) and a backup (`unlock_backup_source`, with and without the `COMMIT`) are the same on both sides.

By rusqlite's code a `SELECT` or a `prepare` in the same thread would wait without end there too; no case tests this. The difference is only in the calls that do not wait in rusqlite.

## Why a user would hit this

A program built with `unlock_notify` uses a shared cache and opens a blob with one connection while another one in the same thread has an open write. With rusqlite it gets an error it can handle. With ox-rusqlite the thread hangs. This is a rare way to use SQLite.

## Suspected area

By the code, not run: `Connection::retrying_from` in `crates/ox-rusqlite/src/lib.rs`. It calls `wait_unlock` for every call that returns `SQLITE_LOCKED_SHAREDCACHE`, and `blob_open` and `table_exists` go through it. `column_exists` and `column_metadata` do too and should behave alike (not tested). In rusqlite 0.44 only the prepare loop (`src/inner_connection.rs`) and the step (`src/raw_statement.rs`) call `wait_for_unlock_notify`.

Related, but not the same: #142 (closed) was about the error code of a deadlock that the library finds.
