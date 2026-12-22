**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985` (3.55.0)
**ox-sqlite commit:** `3678198d6f95468d56f765f6e82b975b8bd65e99`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: timing noise, version mismatch, the progress handler as the cause, probe setup, documented limits, duplicates
**Bug hunter:** OxHunter

## Minimal reproduction

The same INSERT runs 800,000 times while 300 other statements are prepared, first with an interrupt handle taken from the connection, then without. The handle is never used.

```rust
use rusqlite::Connection;
use std::time::Instant;

fn run(n: i64, handle: bool) -> rusqlite::Result<()> {
    let db = Connection::open_in_memory()?;
    db.execute_batch("CREATE TABLE t(a); BEGIN")?;
    let _handle = handle.then(|| db.get_interrupt_handle());
    let mut kept = Vec::new();
    for i in 0..300 {
        kept.push(db.prepare(&format!("SELECT a+{i} FROM t"))?);
    }
    let mut insert = db.prepare("INSERT INTO t VALUES(?1)")?;
    let start = Instant::now();
    for i in 0..n {
        insert.execute([i])?;
    }
    let ms = start.elapsed().as_millis();
    let sum: i64 = db.query_row("SELECT sum(a) FROM t", [], |r| r.get(0))?;
    println!("handle={handle}: sum {sum}, {ms} ms");
    Ok(())
}

fn main() -> rusqlite::Result<()> {
    run(800_000, true)?;
    run(800_000, false)
}
```

Build it in release mode twice: with rusqlite, and with `rusqlite = { package = "ox-rusqlite", git = "https://github.com/timur-shaikhulin/ox-sqlite" }`.

Kept as `checks/6-variant-hunt-2/repro/interrupt-handle-slows-every-statement.sh`.

## Expected (original SQLite)

rusqlite 0.37.0 over SQLite 3.55.0. Each time is the best of 5 rounds, from two separate processes.

```
interrupt_handle	800000 rows, sum 319999600000; n=800000; 109.9 ms (best of 5), 111.9 ms (best of 5)
interrupt_handle_control_none	800000 rows, sum 319999600000; n=800000; 110.5 ms (best of 5), 112.8 ms (best of 5)
```

## Actual (ox-sqlite)

```
interrupt_handle	800000 rows, sum 319999600000; n=800000; 3560.8 ms (best of 5), 3622.7 ms (best of 5); ratio 32.40x, 32.38x
interrupt_handle_control_none	800000 rows, sum 319999600000; n=800000; 357.4 ms (best of 5), 358.9 ms (best of 5); ratio 3.23x, 3.18x
```

The second line is the control without a handle: about 3.2 times slower, which is not what this issue is about. In SQLite the handle costs nothing; in ox-sqlite the same work takes about 10 times longer once a handle exists.

## Why a user would hit this

An application that wants to be able to cancel a long query takes an interrupt handle once for each connection. If it also keeps many statements prepared, every execution then pays, even if nothing is ever cancelled. Only 300 prepared statements were measured; by the code, the cost grows with their number. 300 is more than `prepare_cached` keeps by default (16), so it needs a larger cache or statements that the program holds itself.

## Suspected area

By the code, not measured separately: `crates/ox-rusqlite/src/lib.rs`, `clear_idle_interrupt`. Once a handle was taken, it calls `is_busy` before each execution, and `is_busy` visits every prepared statement of the connection (`sqlite3_next_stmt`, `sqlite3_stmt_busy`). It is called from `execute_with_bound_parameters`, `Rows::new` and `execute_batch`. rusqlite's handle calls `sqlite3_interrupt` and adds no work to a statement.

`get_interrupt_handle` also installs a progress handler that runs every 8 steps of the virtual machine; its share was not measured separately.
