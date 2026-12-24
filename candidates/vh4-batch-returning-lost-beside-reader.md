**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Probe order and timing (reader opened before the write, 200 ms against the default 5 s timeout, both runs of each engine equal), VFS (original on unix, ox default, all in one process), documented limits (README, docs/ox-rusqlite.md), rusqlite 0.44 code (execute_batch steps once, then drop finalizes, and SQLite's own busy handler waits), duplicates #44/#56/#93/#96, explanation against the source (Drop and finalize call l1::finalize directly, only reset calls go_on, record_busy returns 0), quotes against rusqlite.tsv.

## Minimal reproduction

`execute_batch` runs an `INSERT ... RETURNING` while another connection of the file reads. The reader ends after 200 ms, well inside the default busy timeout of 5 seconds. rusqlite waits for it and the row is stored. ox-rusqlite returns `Ok(())` too, but the row is not in the table. The database uses the default rollback journal.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
use rusqlite::{Connection, Result};
use std::{thread, time::Duration};

fn main() -> Result<()> {
    let c = Connection::open("a.db")?;
    c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t VALUES(1,'a'),(2,'b'),(3,'c')")?;
    let a = Connection::open("a.db")?;
    a.execute_batch("BEGIN; SELECT count(*) FROM t")?; // the reader
    let h = thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        a.execute_batch("COMMIT")
    });
    println!("{:?}", c.execute_batch("INSERT INTO t(x) VALUES('n') RETURNING id"));
    h.join().unwrap()?;
    let n: i64 = c.query_row("SELECT count(*) FROM t", [], |r| r.get(0))?;
    println!("rows: {n}");
    Ok(())
}
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

The other cases:

| Case | What it runs |
| --- | --- |
| `batch_returning_then_insert_waits_for_reader` | the same, with a plain `INSERT` after it in the batch |
| `batch_returning_several_rows_waits_for_reader` | `UPDATE t SET x='z' RETURNING id` on three rows |
| `finalize_leaked_returning_waits_for_reader` | the `INSERT` through `prepare` and `query`; after the first row, `Rows` is given to `mem::forget` and `Statement::finalize` ends the statement |

Kept as `checks/6-variant-hunt-4/repro/batch-returning-lost-beside-reader.sh`; it runs the case `batch_returning_waits_for_reader` and the three cases above of the check's probe.

## Expected (original SQLite)

Each line is a case and its value. The table has 3 rows before. `()` is a call that succeeded, `rows` is what a new connection sees afterwards, and `changed` is the number of updated rows it sees.

```
batch_returning_waits_for_reader	() autocommit=true rows=4
batch_returning_then_insert_waits_for_reader	() autocommit=true rows=5
batch_returning_several_rows_waits_for_reader	() changed=3
finalize_leaked_returning_waits_for_reader	id=4 finalize=() autocommit=true rows=4
```

## Actual (ox-sqlite)

```
batch_returning_waits_for_reader	() autocommit=true rows=3
batch_returning_then_insert_waits_for_reader	() autocommit=true rows=4
batch_returning_several_rows_waits_for_reader	() changed=0
finalize_leaked_returning_waits_for_reader	id=4 finalize=err(DatabaseBusy,5) autocommit=true rows=3
```

- In the three batch cases the write is lost and the caller gets no error.
- In the second case only one of the two inserts is stored.
- In the last case the caller does get an error, but SQLite waits and succeeds.

The case `threads_batch_returning_beside_readers` shows the same with threads: four threads each run `INSERT INTO t(x) VALUES('n') RETURNING id` 30 times through `execute_batch`, and four others read in short transactions. The busy timeout is 30 seconds. All 120 rows are there with SQLite. With ox-rusqlite most are missing, and no thread got an error. The number differs between its two runs, so the repro script does not judge this case:

```
FLAKY	threads_batch_returning_beside_readers	errors=[] snapshots_kept=true rows=120	errors=[] snapshots_kept=true rows=21 || errors=[] snapshots_kept=true rows=22
```

With a busy timeout of 0 (`batch_returning_refused`, `finalize_leaked_returning_refused`) both sides give the same result. The difference is only that ox-rusqlite does not wait here.

## Why a user would hit this

A program runs its SQL through `execute_batch`, and one of the statements ends with `RETURNING`, for example because the same text is also used where the id is needed. While another connection of a pool reads, the write is lost, and nothing tells the program.

## Suspected area

By the code, not run: `impl Drop for Statement` and `Statement::finalize` in `crates/ox-rusqlite/src/lib.rs`. A write with `RETURNING` now stays uncommitted at its row, and `Statement::go_on` ends it with a wait for the reader. `Statement::reset` calls `go_on`. `Drop` and `finalize` do not: they call the library's finalize directly. Its commit then needs the reader's lock, the library's busy handler (`record_busy`) says no at once, and SQLite rolls the write back. `Drop` ignores the error. `Connection::execute_batch` steps a statement once and drops it at its first row, so it always takes this way.

Related, but not the same: #44 (closed) was the same loss through `query_row`. #93 (closed) is where a write with `RETURNING` began to stay uncommitted at its row, and #96 (closed) is where `execute_batch` began to stop at the first row.
