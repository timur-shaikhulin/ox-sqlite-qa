**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `3678198d6f95468d56f765f6e82b975b8bd65e99`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: timing and flakiness, the no-interrupt and long-query controls, wrapper code and vdbe.c entry check, rusqlite 0.37/0.44 sources, documented behaviour (README, docs, rustdoc), open issues
**Bug hunter:** OxHunter

## Minimal reproduction

The same program with `rusqlite` 0.44.0 for the expected output, and with `ox-rusqlite` under the name `rusqlite` for the actual one. `interrupt()` is called after the first of two rows was read.

```rust
use rusqlite::{Connection, Result};

fn show<T: std::fmt::Debug>(r: Result<T>) -> String {
    match r {
        Ok(v) => format!("{v:?}"),
        Err(e) => match (e.sqlite_error_code(), e.sqlite_extended_error_code()) {
            (Some(c), Some(x)) => format!("err({c:?},{x})"),
            _ => format!("err({e})"),
        },
    }
}

fn main() -> Result<()> {
    let c = Connection::open_in_memory()?;
    c.execute_batch("CREATE TABLE t(a,b); INSERT INTO t VALUES(1,10); INSERT INTO t VALUES(2,20);")?;
    let handle = c.get_interrupt_handle();
    let mut stmt = c.prepare("SELECT a, b FROM t")?;
    let mut rows = stmt.query([])?;
    let first = show(rows.next().map(|r| r.is_some()));
    handle.interrupt();
    let second = show(rows.next().map(|r| r.is_some()));
    let third = show(rows.next().map(|r| r.is_some()));
    println!("before={first} after_interrupt={second} then={third}");
    Ok(())
}
```

Kept as `checks/6-variant-hunt-2/repro/interrupt-between-rows-ignored.sh`.

## Expected (original SQLite)

```
before=true after_interrupt=err(OperationInterrupted,9) then=false
```

## Actual (ox-sqlite)

```
before=true after_interrupt=true then=false
```

## Why a user would hit this

A program reads rows in a loop and cancels the query from inside the loop or from another thread (a timeout, a Cancel button). With SQLite the next `next()` fails with `OperationInterrupted`. Here the loop still gets a row, and a query close to its end finishes as if it was never cancelled, so the program does not learn of the cancel from the result.

## Suspected area

`crates/ox-rusqlite/src/lib.rs`: `InterruptHandle::interrupt` only sets a flag. The flag is looked at only in the progress handler that `Connection::sync_progress` installs, once in 8 virtual machine steps (`INTERRUPT_PERIOD`). `Statement::step` does not look at it, so a step (or the whole rest of a query) that ends before the next multiple of 8 does not see the interrupt. In rusqlite, 0.37 and 0.44 alike, `interrupt` calls `sqlite3_interrupt`, which SQLite checks at the start of each step of a running statement.

An interrupt of a long query from another thread works (`control_interrupt_long_query_from_thread` is the same on both sides). The doc comment of `Connection::get_interrupt_handle` says the flag is seen "within a few of the library's steps", but not that a query can end without seeing it; "Differences from rusqlite" in `docs/ox-rusqlite.md` does not mention this.
