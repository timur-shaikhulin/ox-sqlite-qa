**Bug hunter:** OxSmith
**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `e1f47d99e1fa25613e1d73a9a0e873626b8e27c7`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: reproduced with a program of its own, three times. The agent added: a sort and `CREATE INDEX` do the same where they need a temporary file; an `UPDATE` differs only inside a transaction, which ox-sqlite's error ends and the original's leaves open; with a rollback journal the `UPDATE` is alike on both sides.

On Linux, when a process has no file descriptor left for a temporary file, `VACUUM`, or a large `UPDATE` in a transaction on a database with a write-ahead log, says "disk I/O error" (extended code 6410, no folder for temporary files). The original says "unable to open database file" (14). The databases are intact on both sides.

## Minimal reproduction

```rust
let c = rusqlite::Connection::open("a.db")?;
c.execute_batch("PRAGMA journal_mode=wal; CREATE TABLE t0(a); INSERT INTO t0 VALUES(1)")?;
let mut full = Vec::new();
while let Ok(f) = std::fs::File::open("/dev/null") { full.push(f); }
println!("{:?}", c.execute_batch("VACUUM"));
```

The check does it with 0 to 11 descriptors left, one after the other, and prints each different answer once.

Kept as `checks/6-out-of-descriptors/repro/no-descriptor-for-a-temporary-file.sh`

## Expected (original SQLite)

```
update_wal      unable to open database file | ok
vacuum_wal      unable to open database file | ok
vacuum_journal  unable to open database file | ok
```

## Actual (ox-sqlite)

```
update_wal      disk I/O error | ok
vacuum_wal      disk I/O error | ok
vacuum_journal  disk I/O error | unable to open database file | ok
```

(Both sides end with `; afterwards: 1 row, ok, ok`.)

## Why a user would hit this

A program at its limit of descriptors. "disk I/O error" makes its operator look for a broken disk, and code that tells the two errors apart rolls back or gives up where it could try again.

## Suspected area

The runtime's `access` for a folder: that no descriptor was left to try it is taken for "not writable", so SQLite finds no folder for temporary files.

