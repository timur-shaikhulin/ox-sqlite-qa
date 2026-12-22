**Likelihood:** Feature 3 × Data 3 × Defaults 2 = 18 (`likelihood:high`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** 777673838b67f50f1b4526739cd6e19484f79033
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (tried: harness mistake, since the same source runs on both sides and the variants that only call `busy_timeout()` are SAME; timing, since both original runs agree; a documented limit, none covers the busy timeout; a duplicate among the existing issues)

## Minimal reproduction

`rusqlite` is rusqlite 0.37 for the expected output and `ox-rusqlite` (under the same name) for the actual one. Run in an empty directory.

```rust
use rusqlite::{Connection, Result};
use std::{sync::mpsc, thread, time::Duration};

fn main() -> Result<()> {
    let a = Connection::open("busy.db")?;
    println!("{}", a.query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0))?);
    a.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0))?;
    a.execute_batch("CREATE TABLE t(x); BEGIN IMMEDIATE; INSERT INTO t VALUES (1);")?;
    let (tx, rx) = mpsc::channel();
    let h = thread::spawn(move || -> Result<usize> {
        let b = Connection::open("busy.db")?;
        b.execute_batch("PRAGMA busy_timeout = 3000")?;
        tx.send(()).ok();
        b.execute("INSERT INTO t VALUES (2)", [])
    });
    rx.recv().ok();
    thread::sleep(Duration::from_millis(400));
    a.execute_batch("COMMIT")?; // A releases the lock well inside B's 3 s
    println!("{:?}", h.join().unwrap()); // B's insert
    Ok(())
}
```

CI reruns it from `checks/6-variant-hunt/repro/pragma-busy-timeout-ignored.sh`.

## Expected (original SQLite)

```
busy_timeout_default	5000
busy_pragma_timeout_contended	b=ok a_commit=ok rows=2
busy_api_after_pragma_contended	b=ok a_commit=ok rows=2
busy_timeout_readback.default	5000
busy_timeout_readback.after_busy_timeout_1234ms	1234
two_writers.delete_pragma	second=ok first_commit=ok rows=2
two_writers.wal_pragma	second=ok first_commit=ok rows=2
```

## Actual (ox-sqlite)

```
busy_timeout_default	0
busy_pragma_timeout_contended	b=err(DatabaseBusy,5) a_commit=ok rows=1
busy_api_after_pragma_contended	b=err(DatabaseBusy,5) a_commit=ok rows=1
busy_timeout_readback.default	0
busy_timeout_readback.after_busy_timeout_1234ms	0
two_writers.delete_pragma	second=err 5 first_commit=ok rows=1
two_writers.wal_pragma	second=err 5 first_commit=ok rows=1
```

`busy_api_after_pragma_contended` runs `PRAGMA busy_timeout = 1` and then `busy_timeout(Duration::from_millis(3000))`: the later call does not take effect either.

## Why a user would hit this

Ordinary programs meet this: setting `PRAGMA busy_timeout` next to `PRAGMA journal_mode=WAL` when opening a connection is a common idiom. With it, a second writer in the same process gets `SQLITE_BUSY` instead of waiting for the first one to commit.

## Suspected area

`crates/ox-rusqlite/src/lib.rs` (by the code, not run): `Connection::busy_timeout` stores the timeout in the Rust `Connection` only, and `Connection::with` installs a library busy handler that just records the wish to wait, so `retrying` can wait with the instance free. `PRAGMA busy_timeout` does not see the Rust value, and setting it replaces that handler with SQLite's own, which sleeps while the call still holds the instance that the lock holder needs in order to commit.
