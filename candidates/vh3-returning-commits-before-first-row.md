**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`; low although the results differ, because it needs another connection or an interrupt between two rows of one `RETURNING`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: A documented difference (docs/ox-rusqlite.md and README do not mention it), duplicates of #44/#56/#57, probe order. The code comment shows it is deliberate, but it is undocumented and visible: others_see=5 against 3, and an interrupt keeps 5 rows against 3. The case inside BEGIN, the dropped statement and the refused commit are SAME.

## Minimal reproduction

An `INSERT ... RETURNING` of two rows runs outside a transaction, and the program stops after the first row. In SQLite the statement is still running: its write transaction is open, nobody else sees the rows, and it can still be interrupted. In ox-rusqlite the write is already committed when the first row is returned.

`rusqlite` is rusqlite 0.44 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
use rusqlite::{Connection, Result};
use std::time::Duration;

const SETUP: &str =
    "CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t VALUES(1,'a'),(2,'b'),(3,'c')";

fn main() -> Result<()> {
    // 1. the state after the first row
    let a = Connection::open("1.db")?;
    a.execute_batch(SETUP)?;
    a.busy_timeout(Duration::ZERO)?;
    let b = Connection::open("1.db")?;
    let mut s = b.prepare("INSERT INTO t(x) VALUES('p'),('q') RETURNING id")?;
    let mut rows = s.query([])?;
    rows.next()?;
    println!("busy={} state={:?} changes={}", b.is_busy(), b.transaction_state(Some("main"))?, b.changes());
    println!("others_see={}", a.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?);
    println!("others_write={:?}", a.execute("INSERT INTO t(x) VALUES('n')", []));

    // 2. an interrupt after the first row
    let c = Connection::open("2.db")?;
    c.execute_batch(SETUP)?;
    let i = c.get_interrupt_handle();
    let mut s = c.prepare("INSERT INTO t(x) VALUES('p'),('q') RETURNING id")?;
    let mut rows = s.query([])?;
    rows.next()?;
    i.interrupt();
    println!("second={:?}", rows.next().map(|r| r.is_some()));
    drop(rows);
    println!("rows={}", c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?);
    Ok(())
}
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-3/repro/returning-commits-before-first-row.sh`; it runs the cases `returning_state_after_first_row` and `interrupt_between_returning_rows` of the check's probe.

## Expected (original SQLite)

The table has 3 rows before. Each line is a case and its value.

```
returning_state_after_first_row	first=true busy=true state=Write changes=0 total=+0 others_see=3 others_write=err(DatabaseBusy,5) end_changes=2 rows=5
interrupt_between_returning_rows	first=true second=err(OperationInterrupted,9) autocommit=true rows=3
```

## Actual (ox-sqlite)

```
returning_state_after_first_row	first=true busy=false state=None changes=2 total=+2 others_see=5 others_write=1 end_changes=2 rows=6
interrupt_between_returning_rows	first=true second=true autocommit=true rows=5
```

- `returning_state_after_first_row`: after the first row, ox-rusqlite says that no statement runs (`busy=false`) and no transaction is open (`state=None`). The other connection already sees both new rows, and can write.
- `interrupt_between_returning_rows`: SQLite ends the statement with `OperationInterrupted` and undoes it (`rows=3`). ox-rusqlite returns the second row and keeps both (`rows=5`).

The same interrupt inside `BEGIN` is the same on both sides (`interrupt_between_returning_rows_in_transaction`). So are a statement dropped after its first row (`returning_dropped_after_first_row`) and a commit hook that refuses (`returning_commit_refused`).

## Why a user would hit this

A program reads the rows of `INSERT ... RETURNING` in a loop and looks at the connection inside the loop, or lets a Cancel button interrupt it there. The cancel then does nothing and the rows stay. Another thread can see and change the new rows before the loop is done.

## Suspected area

By the code, not run: `Statement::step_write` in `crates/ox-rusqlite/src/lib.rs`. Its comment says that a write outside a transaction "is run to its end at once and its rows (`RETURNING`) are kept". The commit is therefore made in the first `next()`. Later calls of `next()` only take the kept rows, and do not look at the interrupt. In SQLite the commit is made when the statement ends (`sqlite3VdbeHalt` in `src/vdbeaux.c`), after the last row.

"Differences from rusqlite" in `docs/ox-rusqlite.md` does not mention this.

Related, but not the same: #44 and #56 (such a write was lost, or run again, while another connection reads) and #57 (an interrupt between the rows of a `SELECT`). All are fixed. Here no other connection has to read.
