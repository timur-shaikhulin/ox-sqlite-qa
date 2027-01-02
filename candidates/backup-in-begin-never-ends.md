**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** 2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985
**ox-sqlite commit:** 92a0470cbd698812d4404bcd9a37878d480af940
**Found by check:** 6 variant hunt (programs through the Rust API on both engines)
**Refuted by a fresh agent:** attempted and failed (journal modes DELETE, PERSIST and WAL, attached databases, BEGIN and SAVEPOINT, eight kinds of write; SQLite documents that writes of the source's own connection update the copy)

## Minimal reproduction

```rust
let from = Connection::open("a.db")?;
let mut to = Connection::open_in_memory()?;
from.execute_batch("CREATE TABLE t(a,b); WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<400) INSERT INTO t SELECT i, zeroblob(900) FROM n")?;
let backup = Backup::new(&from, &mut to)?;
for sql in ["", "UPDATE t SET b=1 WHERE a=1", "UPDATE t SET b=1 WHERE a=-1"] {
    from.execute_batch(sql)?;
    from.execute_batch("BEGIN")?;
    let step = backup.step(20)?;
    from.execute_batch("COMMIT")?;
    println!("{sql:?}: {step:?} {} of {}", backup.progress().remaining, backup.progress().pagecount);
}
```

Kept as the cases `step_in_begin_journal` and `step_in_begin_wal` of `checks/6-database-copies` in ox-sqlite-qa.

## Expected (original SQLite)

```
"": More 82 of 102
"UPDATE t SET b=1 WHERE a=1": More 62 of 102
"UPDATE t SET b=1 WHERE a=-1": More 42 of 102
```

With such a write before every step the backup is done after 6 steps in all.

## Actual (ox-sqlite)

```
"": More 82 of 102
"UPDATE t SET b=1 WHERE a=1": More 82 of 102
"UPDATE t SET b=1 WHERE a=-1": More 82 of 102
```

With such a write before every step it is not done after 100.

## Why a user would hit this

A program that saves its database file a few pages at a time while it goes on writing with the same connection, and makes a step inside a transaction it has opened and not yet used. The original follows the writes of the source's own connection and goes on; ox-rusqlite begins the copy again. If that is so at every step, and a step is less than the whole database, the backup never ends. The copy is right when it does end. A step in a transaction that has read the source database goes on as it should, and so does one outside a transaction, unless the step before was inside such a one or another statement of the connection is running that does not read the source.

## Suspected area

`Backup::step` in `ox-rusqlite`: in a transaction that has read nothing it does not know who has written, and takes each write for another connection's.

## Harness output

```
DIFF	step_in_begin_journal	own "": More 82 of 102; own "UPDATE t SET b=1 WHERE a=1": More 62 of 102; own "UPDATE t SET b=1 WHERE a=-1": More 42 of 102; other "UPDATE t SET b=2 WHERE a=2": More 82 of 102; then a write before each step: done after 5	own "": More 82 of 102; own "UPDATE t SET b=1 WHERE a=1": More 82 of 102; own "UPDATE t SET b=1 WHERE a=-1": More 82 of 102; other "UPDATE t SET b=2 WHERE a=2": More 82 of 102; then a write before each step: not done after 100
```
