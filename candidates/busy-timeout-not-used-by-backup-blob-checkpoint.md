**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** 777673838b67f50f1b4526739cd6e19484f79033
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (tried: harness mistake, the same source runs on both sides with the default 5 s timeout; timing, both original runs agree and the lock is held only a few hundred ms; a documented limit, "connections take turns" does not say the timeout is not used; a duplicate among the existing issues)

## Minimal reproduction

`rusqlite` is rusqlite 0.37 (features `backup`, `blob`) for the expected output and `ox-rusqlite` (under the same name) for the actual one. Run in an empty directory. All connections keep the default busy timeout.

```rust
use rusqlite::backup::Progress;
use rusqlite::{Connection, Result};
use std::{thread, time::Duration};

fn main() -> Result<()> {
    let c = Connection::open("a.db")?;
    c.execute_batch("CREATE TABLE t(a INTEGER, b BLOB); INSERT INTO t VALUES (1, x'0102'), (2, x'0304');")?;
    drop(c);

    // blob_open while another connection holds the lock for 400 ms
    let b = Connection::open("a.db")?;
    b.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
    let a = Connection::open("a.db")?;
    a.execute_batch("BEGIN EXCLUSIVE")?;
    let h = thread::spawn(move || b.blob_open("main", "t", "b", 1, true).map(|_| ()));
    thread::sleep(Duration::from_millis(400));
    a.execute_batch("COMMIT")?;
    println!("blob_open {:?}", h.join().unwrap());

    // backup while the source is locked for 400 ms
    let src = Connection::open("a.db")?;
    src.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
    a.execute_batch("BEGIN EXCLUSIVE")?;
    let h = thread::spawn(move || src.backup("main", "dst.db", None::<fn(Progress)>));
    thread::sleep(Duration::from_millis(400));
    a.execute_batch("COMMIT")?;
    println!("backup {:?}", h.join().unwrap());

    // backup while the destination is locked for 400 ms
    Connection::open("locked.db")?.execute_batch("CREATE TABLE t(x)")?;
    let holder = Connection::open("locked.db")?;
    holder.execute_batch("BEGIN EXCLUSIVE")?;
    let mem = Connection::open_in_memory()?;
    mem.execute_batch("CREATE TABLE s(x); INSERT INTO s VALUES (1)")?;
    let h = thread::spawn(move || mem.backup("main", "locked.db", None::<fn(Progress)>));
    thread::sleep(Duration::from_millis(400));
    holder.execute_batch("COMMIT")?;
    println!("backup {:?}", h.join().unwrap());

    // TRUNCATE checkpoint while a reader holds its snapshot for 500 ms
    let w = Connection::open("w.db")?;
    w.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0))?;
    w.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);")?;
    let r = Connection::open("w.db")?;
    r.execute_batch("BEGIN")?;
    r.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
    let h = thread::spawn(move || {
        thread::sleep(Duration::from_millis(500));
        r.execute_batch("COMMIT")
    });
    w.execute_batch("INSERT INTO t VALUES (2)")?;
    let busy: i64 = w.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
    println!("checkpoint_busy={busy}");
    h.join().unwrap()
}
```

CI reruns it from `checks/6-variant-hunt/repro/busy-timeout-not-used-by-backup-blob-checkpoint.sh`.

## Expected (original SQLite)

```
busy_blob_open_waits	blob_open=ok
busy_backup_source_locked	backup=ok dst_rows=2
busy_backup_destination_locked	backup=ok dst=s
busy_wal_checkpoint_waits_for_reader	checkpoint_busy=0 reader=ok
wal_checkpoint_waits.busy_column	0
```

## Actual (ox-sqlite)

```
busy_blob_open_waits	blob_open=err(DatabaseBusy,5)
busy_backup_source_locked	backup=err(DatabaseBusy,5) dst_rows=-
busy_backup_destination_locked	backup=err(DatabaseBusy,5) dst=t
busy_wal_checkpoint_waits_for_reader	checkpoint_busy=1 reader=ok
wal_checkpoint_waits.busy_column	1
```

## Why a user would hit this

A program that backs up its database, opens a blob or truncates the WAL while another thread is in a short transaction gets `SQLITE_BUSY` (or a checkpoint that reports busy), although the original waits and succeeds.

## Suspected area

`crates/ox-rusqlite/src/lib.rs` (by the code, not run): the library's busy handler never waits, and the wait is done by `Connection::retrying`, which is used only around prepare and step and only retries a `SQLITE_BUSY` return. Blob opening and backup (`serialize_of`, `backup_step`) do not go through it, and `PRAGMA wal_checkpoint` reports busy in its result row instead of returning `SQLITE_BUSY`.
