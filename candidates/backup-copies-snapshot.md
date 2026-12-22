**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `777673838b67f50f1b4526739cd6e19484f79033`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (checked both probes for a harness mistake, README limits, docs/ox-rusqlite.md and existing issues; the rustdoc of `ox_rusqlite::backup` says the source is serialized first, but none of the three results below)

## Minimal reproduction

```rust
use rusqlite::backup::{Backup, Progress}; // `rusqlite` is ox-rusqlite under that name
use rusqlite::{Connection, Result};

fn count(c: &Connection) -> Result<i64> {
    c.query_row("SELECT count(*) FROM t", [], |r| r.get(0))
}

fn main() -> Result<()> {
    // run in an empty directory
    let src = Connection::open("s.db")?;
    src.execute_batch(
        "CREATE TABLE t(x); INSERT INTO t VALUES(zeroblob(20000)),(zeroblob(20000)),(zeroblob(20000))")?;

    // 1. the source is in a write transaction that is rolled back
    src.execute_batch("BEGIN; INSERT INTO t VALUES(1)")?;
    let mut d1 = Connection::open("d1.db")?;
    println!("{:?}", Backup::new(&src, &mut d1)?.step(-1));
    src.execute_batch("ROLLBACK")?;
    println!("rows={:?}", count(&d1));

    // 2. the source is written between two steps
    let mut d2 = Connection::open("d2.db")?;
    {
        let b = Backup::new(&src, &mut d2)?;
        println!("{:?}", b.step(1)?);
        src.execute_batch("INSERT INTO t VALUES(1)")?;
        println!("{:?}", b.step(-1)?);
    }
    println!("rows={:?}", count(&d2));

    // 3. a WAL source
    let w = Connection::open("w.db")?;
    w.query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0))?;
    w.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1)")?;
    w.backup("main", "copy.db", None::<fn(Progress)>)?;
    println!("header_write_version={}", std::fs::read("copy.db").unwrap()[18]);
    let c = Connection::open("copy.db")?;
    println!("{:?}", c.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0)));
    Ok(())
}
```

CI reruns it from `checks/6-variant-hunt/repro/backup-copies-snapshot.sh`.

## Expected (original SQLite)

Value of the original in each CI row (case, value):

```
backup.source_in_write_txn             Busy,rows=err 1
backup_source_in_write_transaction     backup=err(DatabaseBusy,5) dst_tables=0 dst_rows=-
backup.written_between_steps           More,Done,rows=4
backup.wal_source_copy_journal_mode    wal
backup.wal_source_copy_header_byte18   2
backup_of_wal_database_journal_mode    backup=ok dst_journal_mode=wal
```

## Actual (ox-sqlite)

```
backup.source_in_write_txn             Done,rows=4
backup_source_in_write_transaction     backup=ok dst_tables=1 dst_rows=3
backup.written_between_steps           More,Done,rows=3
backup.wal_source_copy_journal_mode    delete
backup.wal_source_copy_header_byte18   1
backup_of_wal_database_journal_mode    backup=ok dst_journal_mode=delete
```

## Why a user would hit this

The backup API is used to copy a database while the program keeps using it. In ox-rusqlite the copy can contain rows that were never committed, and it silently misses rows committed between steps although the backup reports `Done`. The copy of a WAL database is no longer a WAL database.

## Suspected area

By the code, not run: `Backup::new_with_names` in `crates/ox-rusqlite/src/lib.rs` serializes the source into bytes, sets the two WAL version bytes of the header to 1, and backs up from an in-memory copy of those bytes, not from the source connection. `Connection::backup` and `Connection::restore` go through the same function.
