**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Documented INTERRUPT_PERIOD (addressed in the draft), InterruptHandle code and every give/stops call, probe bodies, function control (SAME), duplicates #57, #58, #61.

## Minimal reproduction

A callback of the connection calls `InterruptHandle::interrupt()` while a statement runs. SQLite stops the statement. In ox-rusqlite a short statement runs to its end, and the interrupt is lost.

`rusqlite` is rusqlite 0.44 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
use rusqlite::hooks::Action;
use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::{Connection, Result};

const SETUP: &str =
    "CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t VALUES(1,'a'),(2,'b'),(3,'c')";

fn main() -> Result<()> {
    // 1. from the update hook, at the second of three rows
    let mut c = Connection::open("1.db")?;
    c.execute_batch(SETUP)?;
    let h = c.get_interrupt_handle();
    c.update_hook(Some(move |_: Action, _: &str, _: &str, id: i64| {
        if id == 12 {
            h.interrupt();
        }
    }))?;
    println!("{:?}", c.execute("INSERT INTO t SELECT id+10, x FROM t ORDER BY id", []));

    // 2. from the trace callback, when the statement starts
    let mut c = Connection::open("2.db")?;
    c.execute_batch(SETUP)?;
    let h = c.get_interrupt_handle();
    c.trace_v2(TraceEventCodes::SQLITE_TRACE_STMT, Some(move |_: TraceEvent<'_>| h.interrupt()))?;
    println!("{:?}", c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)));
    Ok(())
}
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-3/repro/interrupt-from-hook-is-lost.sh`; it runs the cases `interrupt_from_update_hook` and `interrupt_from_trace` of the check's probe.

## Expected (original SQLite)

Each line is a case and its value. `rows` is the number of rows in the table afterwards; it was 3 before.

```
interrupt_from_update_hook	err(OperationInterrupted,9) rows=3
interrupt_from_trace	count=err(OperationInterrupted,9)
```

## Actual (ox-sqlite)

```
interrupt_from_update_hook	3 rows=6
interrupt_from_trace	count=3
```

- `interrupt_from_update_hook`: SQLite stops the `INSERT` and undoes it. ox-rusqlite inserts all three rows and reports success.
- `interrupt_from_trace`: SQLite stops the query. ox-rusqlite returns its result.

A call from the authorizer differs too (`interrupt_from_authorizer`: SQLite `err(OperationInterrupted,9)`, ox-rusqlite `()`). It is not counted here: no statement runs then, and SQLite documents the call as having no effect.

## Why a user would hit this

A program watches its own changes in the update hook, or its statements in the trace callback, and stops the statement from there when a limit is reached. With ox-rusqlite a short statement is not stopped, its changes are kept, and the program is not told.

## Suspected area

By the code, not run: `crates/ox-rusqlite/src/lib.rs`. `InterruptHandle::interrupt` only sets a flag of the wrapper. `Interrupt::give` hands it to the library when a statement is prepared or stepped, and in the progress handler, every 500 steps of the virtual machine (`INTERRUPT_PERIOD`). After a user function, an aggregate, a collation and the caller's progress handler it is handed over at once. After the callbacks of `update_hook` and `trace_v2` it is not, so a statement that ends within the next 500 steps does not see it. The comment of `get_interrupt_handle` says that a statement stops "within `INTERRUPT_PERIOD` of the library's steps", but not that an interrupt from a callback can have no effect.

The control `interrupt_from_function_no_reader` (an interrupt from a user function) is the same on both sides.

Related, but not the same: #57 was about an interrupt between two calls of `next()`. It is fixed; this one comes during a call.
