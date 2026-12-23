**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 1 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Duplicate of #56, the busy timeout, the one-process and take-turns limits, the count. commit_may_wait asks only for other connections with txn_state > 0; the holder in EXCLUSIVE locking mode has none, so the first run is rolled back at its commit and the write is run again in its own transaction. CI: calls=2 against 1. The comments on #56 leave only VACUUM and journal_mode open.

## Minimal reproduction

One connection has `PRAGMA locking_mode=EXCLUSIVE` and has read, so it keeps its shared lock without a transaction. Another connection inserts, which cannot commit. SQLite runs the `INSERT` once. ox-rusqlite runs it twice, with its user function.

`rusqlite` is rusqlite 0.44 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, Result};
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::{sync::Arc, time::Duration};

fn main() -> Result<()> {
    let a = Connection::open("a.db")?;
    a.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t VALUES(1,'a'),(2,'b'),(3,'c')")?;
    a.execute_batch("PRAGMA locking_mode=EXCLUSIVE; SELECT count(*) FROM t")?;
    a.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;

    let b = Connection::open("a.db")?;
    b.busy_timeout(Duration::from_millis(200))?;
    let calls = Arc::new(AtomicI64::new(0));
    let n = calls.clone();
    b.create_scalar_function("f", 0, FunctionFlags::SQLITE_UTF8, move |_| Ok(n.fetch_add(1, SeqCst) + 1))?;
    println!("{:?}", b.execute("INSERT INTO t(x) VALUES(f())", []));
    println!("calls: {}", calls.load(SeqCst));
    Ok(())
}
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-3/repro/exclusive-locking-write-runs-twice.sh`; it runs the case `exclusive_locking_reader_write_runs_once` of the check's probe.

## Expected (original SQLite)

The line is the case and its value: the result of the `INSERT`, how often the function was called, and the number of rows afterwards.

```
exclusive_locking_reader_write_runs_once	err(DatabaseBusy,5) calls=1 rows=3
```

## Actual (ox-sqlite)

```
exclusive_locking_reader_write_runs_once	err(DatabaseBusy,5) calls=2 rows=3
```

Both sides give the same error, and no row is added. Only the number of runs differs.

## Why a user would hit this

A program uses `locking_mode=EXCLUSIVE` on one connection and writes on another one, with a user function that has an effect of its own (it makes the next id, counts, or writes a log). The effect happens twice for one `INSERT`.

## Suspected area

By the code, not run: `Connection::commit_may_wait` in `crates/ox-rusqlite/src/lib.rs`. It decides before the write whether the commit may have to wait, by asking whether another connection is in a transaction. A connection with `locking_mode=EXCLUSIVE` holds its lock without one, so the answer is no. The commit then gets `SQLITE_BUSY`, SQLite rolls the write back, and `Statement::step_write` runs it again, this time in a transaction of its own (`waited` is true).

Related: #56 (a write that waits for a reader is rolled back and run again). Its fix covers a reader that is in a transaction. This is a remaining case with a lock held outside a transaction: the write runs twice, not again and again.
