**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** SQLITE_VERSION
**ox-sqlite commit:** OX_COMMIT
**Found by check:** 6 variant hunt (programs through the Rust API on both engines)
**Refuted by a fresh agent:** REFUTED

## Minimal reproduction

```rust
let (from, mut to) = (Connection::open_in_memory()?, Connection::open_in_memory()?);
from.execute_batch("CREATE TABLE t(a,b); WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<400) INSERT INTO t SELECT i, zeroblob(900) FROM n")?;
let backup = Backup::new(&from, &mut to)?;
for sql in ["", "UPDATE t SET b=1 WHERE a=-1", "DELETE FROM t WHERE a=-1", "BEGIN IMMEDIATE; COMMIT", "UPDATE t SET b=1 WHERE a=1"] {
    from.execute_batch(sql)?;
    let step = backup.step(20)?;
    println!("{sql:?}: {step:?} {} of {}", backup.progress().remaining, backup.progress().pagecount);
}
```

Only the last statement changes a row.

Kept as the case `write_between_steps` of `checks/6-database-copies` in ox-sqlite-qa.

## Expected (original SQLite)

```
"": More 82 of 102
"UPDATE t SET b=1 WHERE a=-1": More 62 of 102
"DELETE FROM t WHERE a=-1": More 42 of 102
"BEGIN IMMEDIATE; COMMIT": More 22 of 102
"UPDATE t SET b=1 WHERE a=1": More 82 of 102
```

## Actual (ox-sqlite)

```
"": More 82 of 102
"UPDATE t SET b=1 WHERE a=-1": More 82 of 102
"DELETE FROM t WHERE a=-1": More 82 of 102
"BEGIN IMMEDIATE; COMMIT": More 82 of 102
"UPDATE t SET b=1 WHERE a=1": More 82 of 102
```

## Why a user would hit this

A program that saves its in-memory database a few pages at a time while it goes on working. Every `UPDATE` or `DELETE` that matches no row, and every empty write transaction, between two steps makes the copy begin again; if there is one between any two steps, the backup never ends. The copy itself is right when it does end, and a source that is a file is not affected.

## Suspected area

`Backup::step` in `ox-rusqlite`: what it takes as a sign that a source in memory has changed.
