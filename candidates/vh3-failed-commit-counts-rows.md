**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Probe body (busy timeout 0, reader in a transaction, WAL for the commit-hook case confirmed), step_write/begin_own/end_own code, controls (SAME), timing (no wait involved), duplicate #56.

## Minimal reproduction

A write outside a transaction cannot commit while another connection reads, and is rolled back. In ox-rusqlite `changes()` and `total_changes()` still count its rows. If the write is a `CREATE TABLE`, a `SELECT` that is open on the same connection is also ended with an error.

`rusqlite` is rusqlite 0.44 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
use rusqlite::{Connection, Result};
use std::time::Duration;

const SETUP: &str =
    "CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t VALUES(1,'a'),(2,'b'),(3,'c')";

fn main() -> Result<()> {
    // 1. the counters
    let a = Connection::open("1.db")?;
    a.execute_batch(SETUP)?;
    let b = Connection::open("1.db")?;
    b.execute("INSERT INTO t(x) VALUES('one')", [])?;
    a.execute_batch("BEGIN; SELECT count(*) FROM t")?; // the reader
    b.busy_timeout(Duration::ZERO)?;
    let before = b.total_changes();
    println!("{:?}", b.execute("INSERT INTO t(x) VALUES('p'),('q'),('r')", []));
    println!("changes={} total=+{}", b.changes(), b.total_changes() - before);

    // 2. an open SELECT
    let a = Connection::open("2.db")?;
    a.execute_batch(SETUP)?;
    let b = Connection::open("2.db")?;
    b.busy_timeout(Duration::ZERO)?;
    let mut s = b.prepare("SELECT id FROM t")?;
    let mut rows = s.query([])?;
    rows.next()?;
    a.execute_batch("BEGIN; SELECT count(*) FROM t")?;
    println!("{:?}", b.execute_batch("CREATE TABLE u(y)"));
    println!("next row: {:?}", rows.next().map(|r| r.is_some()));
    Ok(())
}
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-3/repro/failed-commit-counts-rows.sh`; it runs the cases `changes_after_busy_insert`, `changes_after_busy_delete`, `changes_after_commit_hook_refuses_with_reader`, `changes_after_deferred_fk_with_reader` and `open_select_failed_ddl` of the check's probe.

## Expected (original SQLite)

Each line is a case and its value. In the first four, `rows=4` is the number of rows in `t` afterwards, the same as before the write.

```
changes_after_busy_insert	err(DatabaseBusy,5) changes=0 total=+0 rowid=7 autocommit=true rows=4
changes_after_busy_delete	err(DatabaseBusy,5) changes=0 total=+0 rowid=4 autocommit=true rows=4
changes_after_commit_hook_refuses_with_reader	err(ConstraintViolation,531) changes=0 total=+0 rowid=7 autocommit=true rows=4
changes_after_deferred_fk_with_reader	err(ConstraintViolation,787) changes=0 total=+0 rowid=2 autocommit=true rows=4
open_select_failed_ddl	write=err(DatabaseBusy,5) select=[1, 2, 3] end again=()
```

## Actual (ox-sqlite)

```
changes_after_busy_insert	err(DatabaseBusy,5) changes=3 total=+3 rowid=7 autocommit=true rows=4
changes_after_busy_delete	err(DatabaseBusy,5) changes=4 total=+4 rowid=4 autocommit=true rows=4
changes_after_commit_hook_refuses_with_reader	err(ConstraintViolation,531) changes=3 total=+3 rowid=7 autocommit=true rows=4
changes_after_deferred_fk_with_reader	err(ConstraintViolation,787) changes=2 total=+2 rowid=2 autocommit=true rows=4
open_select_failed_ddl	write=err(DatabaseBusy,5) select=[1] err(OperationAborted,516) again=()
```

| Case | The write | Why it cannot commit |
| --- | --- | --- |
| `changes_after_busy_insert` | `INSERT` of 3 rows | the reader, busy timeout 0 |
| `changes_after_busy_delete` | `DELETE FROM t` | the reader, busy timeout 0 |
| `changes_after_commit_hook_refuses_with_reader` | `INSERT` of 3 rows, WAL | the commit hook refuses |
| `changes_after_deferred_fk_with_reader` | `INSERT` of 2 rows | a deferred foreign key |
| `open_select_failed_ddl` | `CREATE TABLE`, a `SELECT` open | the reader, busy timeout 0 |

- In the first four cases the write failed, but the counters say 3, 4, 3 and 2 rows.
- In the last case the program loses rows 2 and 3 of its own `SELECT`, which ends with `SQLITE_ABORT_ROLLBACK` (516).

These controls are the same on both sides: a write that commits (`control_changes_commit_hook_allows_with_reader`), one that breaks a constraint while it runs (`changes_after_constraint_with_reader`), and the open `SELECT` with a failed `INSERT` or `DROP TABLE` (`open_select_failed_insert`, `open_select_failed_drop`).

## Why a user would hit this

A program compares `total_changes()` before and after some work to know whether anything was changed, for example to mark a document as modified or to clear a cache. After a write that failed because of a reader, the answer is wrong. The other variant needs a loop over a `SELECT` that creates a table on the same connection.

## Suspected area

By the code, not run: `crates/ox-rusqlite/src/lib.rs`. When another connection of the file reads, `Statement::step_write` runs the write in a transaction of its own (`Connection::begin_own`). The write then ends with success inside that transaction, and SQLite sets its counters. The `COMMIT` after it fails, and `Connection::end_own` runs a `ROLLBACK` statement. That is not the same as a failed commit of the write itself: there `sqlite3VdbeHalt` (`src/vdbeaux.c`) sets the number of changes to 0 and calls `sqlite3RollbackAll` with `SQLITE_OK`. The `ROLLBACK` statement (`OP_AutoCommit` in `src/vdbe.c`) calls it with `SQLITE_ABORT_ROLLBACK`, which ends the open reads of the connection if the schema was changed.

Related, but not the same: #56 (a waiting write was rolled back and run again). It is fixed; these cases are about what is left after a write that fails.
