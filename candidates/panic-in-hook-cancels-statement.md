**Likelihood:** Feature 1 × Data 2 × Defaults 2 = 4 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `3678198d6f95468d56f765f6e82b975b8bd65e99`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: by-design and documentation, rusqlite 0.37 and 0.44 hook sources, build profile (the original finishes, so panics unwind), controls returning false and true, the wal_hook claim, signatures used by the program, open issues
**Bug hunter:** OxHunter

## Minimal reproduction

The same program with `rusqlite` 0.44.0 for the expected output, and with `ox-rusqlite` under the name `rusqlite` for the actual one, both with the feature `hooks`. The panic messages on stderr are left out.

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

fn count(c: &Connection) -> Result<i64> {
    c.query_row("SELECT count(*) FROM t", [], |r| r.get(0))
}

fn main() -> Result<()> {
    let mut c = Connection::open_in_memory()?;
    c.execute_batch("CREATE TABLE t(a)")?;
    c.commit_hook(Some(|| -> bool { panic!("hook") }))?;
    let insert = show(c.execute("INSERT INTO t VALUES(1)", []));
    c.commit_hook(None::<fn() -> bool>)?;
    println!("insert={insert} rows={}", show(count(&c)));

    let mut c = Connection::open_in_memory()?;
    c.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES(1)")?;
    c.progress_handler(1, Some(|| -> bool { panic!("progress") }))?;
    println!("query={}", show(count(&c)));
    Ok(())
}
```

Kept as `checks/6-variant-hunt-2/repro/panic-in-hook-cancels-statement.sh`.

## Expected (original SQLite)

```
insert=1 rows=1
query=1
```

## Actual (ox-sqlite)

```
insert=err(ConstraintViolation,531) rows=0
query=err(OperationInterrupted,9)
```

## Why a user would hit this

A commit hook that only counts or logs commits panics (an `unwrap` on a closed channel, for example). With rusqlite the panic is caught and the commit goes on. Here the commit is rolled back, the statement fails with a constraint error that names no constraint of the table, and the row is not saved. In the same way a progress handler that panics stops the query.

## Suspected area

`crates/ox-rusqlite/src/lib.rs`: the closures made in `Connection::commit_hook` and `Connection::sync_progress` return 1 when `catch_unwind` caught a panic (`Err(_) => 1`), which SQLite takes for "roll back" and "interrupt". In rusqlite, 0.37 and 0.44 alike (`src/hooks/mod.rs`, `call_boxed_closure`), the result is `r.unwrap_or_default()`, so a panic counts as `false`: go on.

By the code, not run: `Connection::wal_hook` has the same difference (an error after a panic, where rusqlite returns `SQLITE_OK`). "Differences from rusqlite" in `docs/ox-rusqlite.md` does not mention this.
