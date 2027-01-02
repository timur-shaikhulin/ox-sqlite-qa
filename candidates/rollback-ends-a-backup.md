**Likelihood:** Feature 2 × Data 3 × Defaults 2 = 12 (`likelihood:medium`)
**SQLite version:** 2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985
**ox-sqlite commit:** 92a0470cbd698812d4404bcd9a37878d480af940
**Found by check:** 6 variant hunt (programs through the Rust API on both engines)
**Refuted by a fresh agent:** attempted and failed (five journal modes, page caches large and small, INSERT, UPDATE, DELETE, CREATE TABLE, savepoints, failing statements, four step sizes, file, temporary and memory sources; the original handles this rollback on purpose, in `sqlite3BackupUpdate` and `sqlite3BackupRestart`)

## Minimal reproduction

```rust
let from = Connection::open("a.db")?;
let mut to = Connection::open_in_memory()?;
from.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(a INTEGER PRIMARY KEY, b); WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<2000) INSERT INTO t SELECT i, zeroblob(3000) FROM n")?;
let backup = Backup::new(&from, &mut to)?;
println!("{:?}", backup.step(1000));
from.execute("INSERT INTO t VALUES(5000,1),(1,1)", []).unwrap_err(); // UNIQUE constraint failed
for _ in 0..3 {
    println!("{:?}", backup.step(1000));
}
```

`BEGIN; UPDATE t SET b=1 WHERE a=1; ROLLBACK` in the place of the `INSERT` gives the same. Kept as the cases `constraint_between_steps_*` and `rollback_between_steps_*` of `checks/6-database-copies` in ox-sqlite-qa.

## Expected (original SQLite)

```
Ok(More)
Ok(More)
Ok(More)
Ok(Done)
```

(The original begins again after a rollback in WAL mode.)

## Actual (ox-sqlite)

```
Ok(More)
Err(SqliteFailure(Error { code: SystemIoFailure, extended_code: 266 }, Some("disk I/O error")))
Err(SqliteFailure(Error { code: SystemIoFailure, extended_code: 266 }, Some("disk I/O error")))
Err(SqliteFailure(Error { code: SystemIoFailure, extended_code: 266 }, Some("disk I/O error")))
```

The destination is left without the copy.

## Why a user would hit this

A program that saves its database a few pages at a time while it works on with the same connection. In WAL mode one statement that fails after it has changed something, a UNIQUE constraint for example, or one transaction that is rolled back, is enough, once about 2 MB have been copied. With a rollback journal the transaction has to change more than the page cache holds (2 MB unless set otherwise), pages among them that were copied a while before. Nothing is wrong with the disk, but the error says so, and that backup cannot go on.

Not affected: databases smaller than about 2 MB, sources in memory, and a transaction that is committed. `Connection::backup` is affected only if its progress closure makes such a rollback on the same connection.

**Until it is repaired:** use `Connection::backup` (without writing in its progress closure), or copy all pages in one step (`step(-1)`): neither is affected by such a rollback before or after it. After the error a new `Backup` works, with the same connections.

## Suspected area

`Backup` in `ox-rusqlite`: the file in memory that the pages pass through, a piece at a time. The library writes a page that has changed once more, and reads it before; those of an earlier piece are no longer there, nor, after about 2 MB more, in the cache.

## Harness output

```
DIFF	constraint_between_steps_wal	Done, the copy is the source	disk I/O error, the copy is another
```
