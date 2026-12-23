**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Behaviour rusqlite does not define, a documented difference, a probe mistake. rusqlite 0.44 execute_batch calls stmt.step()? once per statement; ox-rusqlite loops 'while stmt.step()? {}'. No document mentions the difference. The plain-write and RETURNING batches are SAME.

## Minimal reproduction

`execute_batch` with a statement that returns rows. rusqlite steps such a statement once, so it stops at the first row. ox-rusqlite steps it until there are no more rows. `rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. This is an excerpt of the probe.

```rust
// 1. batch_select_calls_function: t has three rows, f counts its calls
c.create_scalar_function("f", 1, FunctionFlags::SQLITE_UTF8, move |_| Ok(add(&n1)))?;
c.execute_batch("SELECT f(id) FROM t")?;

// 2. batch_select_error_in_second_row: abs() of the second value overflows
c.execute_batch("CREATE TABLE n(a); INSERT INTO n VALUES(1),(-9223372036854775808),(2)")?;
c.execute_batch("SELECT abs(a) FROM n");

// 3. batch_incremental_vacuum: the freelist is counted before and after
c.execute_batch(
    "PRAGMA page_size=1024; PRAGMA auto_vacuum=2; CREATE TABLE t(x);
     INSERT INTO t VALUES(zeroblob(100000)); DELETE FROM t",
)?;
c.execute_batch("PRAGMA incremental_vacuum(10)")?;
```

Kept as `checks/6-variant-hunt-3/repro/execute-batch-runs-to-the-end.sh`; it runs the cases `batch_select_calls_function`, `batch_select_error_in_second_row` and `batch_incremental_vacuum` of the check's probe.

## Expected (original SQLite)

The value of the original in each CI row (case, value):

```
batch_select_calls_function	() calls=1
batch_select_error_in_second_row	()
batch_incremental_vacuum	() freed=1
```

## Actual (ox-sqlite)

```
batch_select_calls_function	() calls=3
batch_select_error_in_second_row	err(Unknown,1)
batch_incremental_vacuum	() freed=10
```

Two control cases are the same on both sides: a batch of plain writes, and a batch with `INSERT ... RETURNING` of three rows followed by a `DELETE`.

## Why a user would hit this

A program moved from rusqlite runs a script or a maintenance step with `execute_batch`, and the script has a query or a PRAGMA that returns rows. A batch that passed can now stop with an error from a later row, and a function with side effects is called more often. For `PRAGMA incremental_vacuum(10)` the result here is what the statement asks for, and rusqlite frees only one page; it is listed because the two differ.

## Suspected area

By the code: `Connection::execute_batch` in `crates/ox-rusqlite/src/lib.rs` has the loop `while stmt.step()? {}`, and its comment says "each stepped to completion". `execute_batch` in rusqlite 0.44.0 (`src/lib.rs`) calls `stmt.step()?` once for each statement. rusqlite's documentation does not say how many rows are read.
