**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Timing nondeterminism (200 ms / 500 ms, both runs equal), SQLite's documented freedom around interrupts, duplicates of #57/#58, the VDBE code. OP_AutoCommit commits and then goes to vdbe_return, where the progress handler at period 1 sets SQLITE_INTERRUPT; CI shows the error together with rows=4 and autocommit=true. A finished COMMIT reported as interrupted is not covered by SQLite's documentation.

## Minimal reproduction

A `COMMIT` waits for a reader on another connection. `interrupt()` is called during the wait, and later the reader ends. ox-rusqlite then commits the transaction, but tells the caller that the `COMMIT` failed with `OperationInterrupted`. The database uses the default rollback journal.

`rusqlite` is rusqlite 0.44 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
use rusqlite::{Connection, Result};
use std::{thread, time::Duration};

fn main() -> Result<()> {
    let a = Connection::open("a.db")?;
    a.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t VALUES(1,'a'),(2,'b'),(3,'c')")?;
    let b = Connection::open("a.db")?;
    b.busy_timeout(Duration::from_secs(10))?;
    b.execute_batch("BEGIN; INSERT INTO t(x) VALUES('n')")?;
    a.execute_batch("BEGIN; SELECT count(*) FROM t")?; // the reader

    let i = b.get_interrupt_handle();
    let h1 = thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        i.interrupt();
    });
    let h2 = thread::spawn(move || {
        thread::sleep(Duration::from_millis(500));
        a.execute_batch("COMMIT").map(|()| a)
    });
    println!("commit: {:?}", b.execute_batch("COMMIT"));
    h1.join().unwrap();
    let a = h2.join().unwrap()?;
    println!("autocommit: {}", b.is_autocommit());
    println!("rollback: {:?}", b.execute_batch("ROLLBACK"));
    let n: i64 = a.query_row("SELECT count(*) FROM t", [], |r| r.get(0))?;
    println!("rows: {n}");
    Ok(())
}
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-3/repro/interrupt-while-commit-waits.sh`; it runs the cases `interrupt_commit_wait`, `interrupt_begin_immediate_wait` and `interrupt_pragma_read_wait` of the check's probe.

## Expected (original SQLite)

The table has 3 rows before. Each line is a case and its value: the result of the call that waited, `is_autocommit()`, the result of a `ROLLBACK` after it, and the number of rows seen by the other connection.

```
interrupt_commit_wait	() autocommit=true rollback=err(Unknown,1) rows=4
interrupt_begin_immediate_wait	() autocommit=false rollback=() rows=3
interrupt_pragma_read_wait	0 autocommit=true rollback=err(Unknown,1) rows=3
```

## Actual (ox-sqlite)

```
interrupt_commit_wait	err(OperationInterrupted,9) autocommit=true rollback=err(Unknown,1) rows=4
interrupt_begin_immediate_wait	err(OperationInterrupted,9) autocommit=true rollback=err(Unknown,1) rows=3
interrupt_pragma_read_wait	err(OperationInterrupted,9) autocommit=true rollback=err(Unknown,1) rows=3
```

| Case | The call that waits | What it waits for |
| --- | --- | --- |
| `interrupt_commit_wait` | `COMMIT` after an insert | a reader |
| `interrupt_begin_immediate_wait` | `BEGIN IMMEDIATE` | a writer (`BEGIN IMMEDIATE`) |
| `interrupt_pragma_read_wait` | `PRAGMA user_version` | `BEGIN EXCLUSIVE` |

- `interrupt_commit_wait` is the harmful one. The error says that the `COMMIT` was interrupted, but `rows=4` shows that the new row is committed.
- In the other two cases the error is true: no transaction was begun, and no value was read. SQLite's documentation leaves room for stopping there. They are listed because the cause is the same.

An `INSERT` outside a transaction that waits is the same on both sides, for a reader (`interrupt_insert_wait_for_reader`: it succeeds) and for a writer (`interrupt_insert_wait_for_writer`: it is interrupted).

## Why a user would hit this

A program calls `interrupt()` from a timer or a Cancel button while the connection's `COMMIT` waits for a reader. It gets an error, takes the transaction as not done, and runs it again: the rows are then in the table twice. SQLite's `COMMIT` returns success here.

## Suspected area

By the code, not run: `Connection::retrying_start` in `crates/ox-rusqlite/src/lib.rs`. When an interrupt was raised during the wait, it sets the progress handler to every single step (`sync_progress(l, 1)`) before the call is made again, so that the statement stops "once it has its lock". For a `COMMIT` that is too late. SQLite's `sqlite3VdbeExec` (`src/vdbe.c`) does the commit in `OP_AutoCommit` and then goes to `vdbe_return`, which calls the progress handler once more. Its answer turns the finished `COMMIT` into `SQLITE_INTERRUPT`. The original only sets a flag, which these short programs do not look at after the wait.

The comment of `retrying_start` says that "a COMMIT of our own" is not stopped. A `COMMIT` of the caller is.

Related, but not the same: #57 (an interrupt between two rows was ignored) and #58 (an interrupt with no statement running stopped the next query). Both are fixed; here a statement is running and waits.
