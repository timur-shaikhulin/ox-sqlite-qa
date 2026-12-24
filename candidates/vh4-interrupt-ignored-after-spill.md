**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 2 = 4 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Timing (interrupt 50 ms after row 5,000 of 2,000,000, both runs of each engine equal), the control without a reader (not among the DIFF or FLAKY rows, so SAME), SQLite's documented freedom for a nearly finished operation (does not apply), explanation against the source (sync_progress acts only when busy_wanted is not set, record_busy sets it, attempt clears it only before the next call; pagerStress asks for the lock through syncJournal), duplicates #57/#58/#90/#91, documented limits, quotes against CI and sqlite.h.in.

## Minimal reproduction

One connection reads. Another one runs a long `INSERT` that changes more pages than its cache holds, so SQLite tries to write some of them to the file early and finds the reader in the way. After that, `interrupt()` no longer stops the statement in ox-rusqlite: it runs to its end. The database uses the default rollback journal.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. This is an excerpt of the probe.

```rust
// a and c are connections of one file with the table t(id INTEGER PRIMARY KEY, x) of 3 rows
c.execute_batch("PRAGMA synchronous=OFF; PRAGMA cache_size=10")?;
c.busy_timeout(Duration::from_millis(0))?;
a.execute_batch("BEGIN; SELECT count(*) FROM t")?; // the reader stays
// f() returns 1 and tells a thread, which calls interrupt() 50 ms later
let h = c.get_interrupt_handle();

c.execute_batch("BEGIN")?; // only in interrupt_after_spill_in_transaction
c.execute(
    "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2000000)
     INSERT INTO t(x) SELECT CASE WHEN i=5000 THEN f() ELSE zeroblob(40) END FROM n",
    [],
)
```

Kept as `checks/6-variant-hunt-4/repro/interrupt-ignored-after-spill.sh`; it runs the cases `interrupt_after_spill` and `interrupt_after_spill_in_transaction` of the check's probe.

## Expected (original SQLite)

Each line is a case and its value: the result of the `INSERT`, `is_autocommit()` after it, and the rows a new connection sees once the reader is closed.

```
interrupt_after_spill	err(OperationInterrupted,9) autocommit=true rows=3
interrupt_after_spill_in_transaction	err(OperationInterrupted,9) autocommit=true rows=3
```

## Actual (ox-sqlite)

```
interrupt_after_spill	err(DatabaseBusy,5) autocommit=true rows=3
interrupt_after_spill_in_transaction	2000000 autocommit=false rows=err(DatabaseBusy,5)
```

- In a transaction, the `INSERT` reports success with all 2,000,000 rows, and the transaction stays open. SQLite stops the statement and rolls the transaction back.
- Outside a transaction, the caller gets `DatabaseBusy` in place of `OperationInterrupted`. No row is stored on either side.
- `rows=err(DatabaseBusy,5)` in the second line is the new connection, refused because the writer's transaction is still open.

SQLite's documentation of `sqlite3_interrupt` says: "If the interrupted SQL operation is an INSERT, UPDATE, or DELETE that is inside an explicit transaction, then the entire transaction will be rolled back automatically." It leaves room for an operation that is "very nearly finished", but here the interrupt comes 50 ms after row 5,000 of 2,000,000.

The same refused write also shows in the case `spill_in_transaction_calls_handler`: SQLite asks the program's busy handler there (`[0 | 1 | 2]` during the `INSERT`), ox-rusqlite does not (`[]`). SQLite's documentation does not promise that call, and the results are the same.

The control `control_interrupt_long_insert`, the same `INSERT` without a reader, gives the same result on both sides.

## Why a user would hit this

A program stops a long import or a large `UPDATE` with `interrupt()` from a Cancel button or a timer, while another connection reads. The import goes on to its end, and in a transaction it then looks as if it was never cancelled. The probe uses a very small cache and no busy timeout to get there quickly. A statement that changes more than the cache holds is needed in any case.

## Suspected area

By the code, not run: the progress handler that `Connection::sync_progress` sets in `crates/ox-rusqlite/src/lib.rs`. It acts on an interrupt only while `busy_wanted` is not set, because a statement that was refused a lock is about to wait. When the cache is full, SQLite's `pagerStress` (`src/pager.c`) asks the busy handler in the middle of the statement, which sets `busy_wanted`. SQLite then keeps the page in memory and goes on. `busy_wanted` is only cleared before the next call into the library (`Connection::attempt`), so for the rest of this statement the interrupt is not looked at.

Related, but not the same: #57, #58, #90 and #91 (all closed) are about an interrupt between two rows, with no statement running, from a callback, and during a wait. Here the statement is running and does not wait.
