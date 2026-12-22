**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** 777673838b67f50f1b4526739cd6e19484f79033
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (tried: a documented limit, the docs refuse a file only to another process and say nothing about `ATTACH`; harness mistake, the same source runs on both sides with a 1 s busy timeout; nondeterminism, both original runs agree; a duplicate among the existing issues)

## Minimal reproduction

`rusqlite` is rusqlite 0.37 for the expected output and `ox-rusqlite` (under the same name) for the actual one. Run in an empty directory.

```rust
use rusqlite::{Connection, Result};
use std::time::Duration;

fn main() -> Result<()> {
    let a = Connection::open("a.db")?;
    a.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1), (2), (3);")?;

    let b = Connection::open("b.db")?;
    b.busy_timeout(Duration::from_millis(1000))?;
    println!("{:?}", b.execute("ATTACH 'a.db' AS x", [])); // fails while `a` is open
    println!("{:?}", b.query_row("SELECT count(*) FROM x.t", [], |r| r.get::<_, i64>(0)));
    Ok(())
}
```

The other order fails too: after `b` has attached `a.db` and read it, a new connection to `a.db` can neither insert nor count rows.

CI reruns it from `checks/6-variant-hunt/repro/attach-file-open-in-another-connection-busy.sh`.

## Expected (original SQLite)

```
attach_file_open_in_another_connection	attach=ok rows=3
open_file_attached_by_another_connection	insert=ok rows=3
```

## Actual (ox-sqlite)

```
attach_file_open_in_another_connection	attach=err(DatabaseBusy,5) rows=err(Unknown,1)
open_file_attached_by_another_connection	insert=err(DatabaseBusy,5) rows=err(DatabaseBusy,5)
```

## Why a user would hit this

An application that keeps a connection (or a pool) on one database and attaches that file from the connection of another database, for a cross-database query or a copy, gets `SQLITE_BUSY` for as long as the other connection stays open.

## Suspected area

`Connection::open_c_only` in `crates/ox-rusqlite/src/lib.rs` (by the code, not run): the engine instance is chosen by the main database's file only, so an attached file that is another connection's main database is opened by a second instance, which is refused like another process.
