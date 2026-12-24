**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 1 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 8 real projects (the test `test_the_cache_does_not_serve_a_store_deleted_and_recreated` of rtk)
**Refuted by a fresh agent:** REVIEW

## Minimal reproduction

A program's "reset": it deletes the file of a WAL database and makes the database anew, while an idle connection to the old one is still open. The `-wal` and `-shm` files stay.

```rust
use rusqlite::{Connection, Result};

const DB: &str = "store.db";

fn make() -> Result<Connection> {
    let db = Connection::open(DB)?;
    db.execute_batch("PRAGMA journal_mode=WAL")?;
    db.execute_batch("CREATE TABLE t(a)")?;
    Ok(db)
}

fn main() {
    let old = make().unwrap();
    std::fs::remove_file(DB).unwrap();

    let new = make();
    println!("the new database: {:?}", new.as_ref().map(|_| "made"));
    if let Ok(db) = &new {
        println!("insert: {:?}", db.execute("INSERT INTO t VALUES(1)", []));
    }
    drop(new);
    println!("once more: {:?}", make().map(|_| "made").map_err(|e| e.to_string()));
    drop(old);
    let n: Result<i64> = Connection::open(DB).and_then(|db| db.query_row("SELECT count(*) FROM t", [], |r| r.get(0)));
    println!("rows after the old connection is closed: {n:?}");
}
```

`rusqlite` is rusqlite 0.43.0 over SQLite 3.55.0 for the expected output, and `ox-rusqlite` under the same name for the actual one.

Kept as `checks/8-real-projects/repro/replaced-wal-file.sh`.

## Expected (original SQLite)

```
the new database: Ok("made")
insert: Ok(1)
once more: Err("table t already exists in CREATE TABLE t(a) at offset 13")
rows after the old connection is closed: Ok(1)
```

## Actual (ox-sqlite)

```
the new database: Err(SqliteFailure(Error { code: SystemIoFailure, extended_code: 3850 }, Some("disk I/O error")))
once more: Err("disk I/O error")
rows after the old connection is closed: Err(SqliteFailure(Error { code: Unknown, extended_code: 1 }, Some("no such table: t")))
```

The new database cannot be made until every connection to the old one is closed. If the program deletes `store.db-wal` and `store.db-shm` too, there is no difference.

## Why a user would hit this

A program keeps a connection (a pool, a cache for each thread), and its data file is deleted while it runs, by the user or by its own "clear" command. It then makes a new store. With SQLite it works; with ox-sqlite it gets "disk I/O error", which sounds like a broken disk. rtk has a test for exactly this case.

SQLite's documentation warns against deleting a file that is open, and two databases that write to one `-shm` file can damage each other. ox-sqlite refuses for that reason, and a test of its own expects the refusal (`a_database_moved_and_a_new_one_by_its_name` in `crates/ox-rusqlite/tests/excl.rs`). What a user cannot know: "Differences from rusqlite" in `docs/ox-rusqlite.md` says nothing about it, and the error does not say what to do.

ox-sqlite#207 is about the same shared file, in another situation: there the old database has no log, the new one is made, and a read by the old connection stops it later.

## Suspected area

By the code, not run: `shared::Use::new` in `crates/ox-sqlite/src/crt/posix.rs` refuses the index of a second database whose `-shm` file is the one of a database in use.
