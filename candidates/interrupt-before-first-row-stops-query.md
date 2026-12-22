**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `3678198d6f95468d56f765f6e82b975b8bd65e99`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: timing, SQLite's own flag reset in sqlite3Step and its documentation, every place the wrapper clears the flag, overlap with the between-rows report, docs, open issues
**Bug hunter:** OxHunter

## Minimal reproduction

The same program with `rusqlite` 0.44.0 for the expected output, and with `ox-rusqlite` under the name `rusqlite` for the actual one. `interrupt()` is called when no statement is running: `query` was called, but no row was read yet.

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
    let mut stmt = c.prepare("SELECT count(*) FROM t WHERE a > 0")?;
    let mut rows = stmt.query([])?;
    handle.interrupt(); // nothing runs yet
    let r = show(rows.next().map(|r| r.is_some()));
    println!("row={r}");
    Ok(())
}
```

Kept as `checks/6-variant-hunt-2/repro/interrupt-before-first-row-stops-query.sh`.

## Expected (original SQLite)

```
row=true
```

## Actual (ox-sqlite)

```
row=err(OperationInterrupted,9)
```

## Why a user would hit this

A program cancels "whatever runs now" on a connection, for example from a timer thread that is a little late, while the next query was already made with `query` but its first row was not read yet. SQLite documents that an interrupt with no running statement has no effect on statements started after it. Here the new query fails with `OperationInterrupted`.

## Suspected area

`crates/ox-rusqlite/src/lib.rs`: `InterruptHandle::interrupt` sets a flag. An idle connection's flag is cleared (`clear_idle_interrupt`) in `Rows::new`, that is when `query` is called, and not when the statement really starts, at its first step. A flag set between the two stays set, and the progress handler (`Connection::sync_progress`, called once in 8 virtual machine steps) then stops the query, unless it is so short that it ends before that. SQLite clears its own flag at the first step of a statement when no other one runs, and rusqlite, 0.37 and 0.44 alike, calls `sqlite3_interrupt` directly.

"Differences from rusqlite" in `docs/ox-rusqlite.md` does not mention this.
