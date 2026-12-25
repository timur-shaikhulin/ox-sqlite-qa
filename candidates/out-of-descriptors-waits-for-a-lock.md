**Bug hunter:** OxSmith
**Likelihood:** Feature 2 × Data 1 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `e1f47d99e1fa25613e1d73a9a0e873626b8e27c7`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: reproduced with a program of its own, three times. The documents do not mention it, and the busy timeout is the same on both sides. The agent added: `Connection::open` succeeds and the first statement fails; with a busy timeout of 0 "database is locked" comes at once, "locking protocol" still after 10 s; the feature `byte_range_locks` does not have the fault.

On Linux, when a process has almost no file descriptors left, the first statement on a newly opened database (or `ATTACH`) waits: it says "database is locked" after 5 s, or with a write-ahead log "locking protocol" after 10 s. Nobody has the database locked. The original says "unable to open database file" at once. The databases are intact on both sides and go on when there are descriptors again. oxlift 0.2.26 did not have the fault.

## Minimal reproduction

```rust
// under `ulimit -n 60`
let mut open = Vec::new();
for i in 0.. {
    let c = rusqlite::Connection::open(format!("{i}.db"))?;
    // from some i on: an error after 5 seconds
    c.execute_batch("CREATE TABLE t0(a); INSERT INTO t0 VALUES(1)")?;
    open.push(c);
}
```

The check does it with 0 to 11 descriptors left, one after the other, and prints each different answer once. `new`: a new database is made. `attach`: another is attached and written.

Kept as `checks/6-out-of-descriptors/repro/out-of-descriptors-waits-for-a-lock.sh`

## Expected (original SQLite)

```
new_journal     unable to open database file: DIR/new.db | unable to open database file | ok
new_wal         unable to open database file: DIR/new.db | unable to open database file | ok
attach_journal  unable to open database: DIR/b.db | unable to open database file | ok
attach_wal      unable to open database: DIR/b.db | unable to open database file | ok
```

## Actual (ox-sqlite)

```
new_journal     unable to open database file: DIR/new.db | disk I/O error | database is locked, after seconds of waiting | ok
new_wal         unable to open database file: DIR/new.db | disk I/O error | database is locked, after seconds of waiting | unable to open database file | locking protocol, after seconds of waiting | ok
attach_journal  unable to open database: DIR/b.db | disk I/O error | database is locked, after seconds of waiting | ok
attach_wal      unable to open database: DIR/b.db | disk I/O error | database is locked, after seconds of waiting | unable to open database file | locking protocol, after seconds of waiting | ok
```

(Both sides end with `; afterwards: 1 row, ok, ok`.)

## Why a user would hit this

A server that holds a database open for each customer reaches the usual limit of 1024 descriptors. The error then sends its operator to look for a lock, and each attempt holds a thread for 5 to 10 seconds.

## Suspected area

The file locks of the runtime on Linux: that the system's list of locks could not be read is taken for "somebody holds a lock".

