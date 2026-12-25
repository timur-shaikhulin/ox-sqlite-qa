**Bug hunter:** OxSmith
**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `3afe2bb27bc4008eb0d6f725d878832c6963cdb8`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: reproduced with a program of its own (4 KiB pages, ordinary text rows): a file of 2,146,582,528 bytes is copied, one of 2,150,690,816 is not. The machine's memory is not the cause, both sides are files, and no limit of backups is documented.

`Connection::backup`, `Connection::restore` and `Backup` cannot copy a database file of 2 GiB or more: the first step fails with "out of memory". Smaller databases are copied, but the process needs about three times the size of the file in memory (1.5 GB for 500 MB), and the copy takes more than three times as long.

## Minimal reproduction

```rust
use rusqlite::{backup::Progress, Connection};
let c = Connection::open("from.db")?;
c.execute_batch(
    "PRAGMA page_size=65536; PRAGMA journal_mode=off; PRAGMA synchronous=off;
     CREATE TABLE t(a INTEGER PRIMARY KEY, b);
     WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2100)
     INSERT INTO t SELECT i, zeroblob(1<<20) FROM n",
)?;
c.backup("main", "to.db", None::<fn(Progress)>)?;
```

`VACUUM INTO 'to.db'` copies the same database without an error and with little memory.

Kept as `checks/6-database-copies/repro/backup-of-2-gib-out-of-memory.sh`

## Expected (original SQLite)

```
copy_backup_2100    Ok(()), the copy has (rows, bytes) Ok((2100, 2202009600.0))
copy_restore_2100   Ok(()), the copy has (rows, bytes) Ok((2100, 2202009600.0))
memory_backup_500   36 MB
memory_restore_500  36 MB
time_file_to_file   139 ms
```

## Actual (ox-sqlite)

```
copy_backup_2100    Err(SqliteFailure(Error { code: OutOfMemory, extended_code: 7 }, Some("out of memory"))), the copy has (rows, bytes) Err(SqliteFailure(Error { code: Unknown, extended_code: 1 }, Some("no such table: t")))
copy_restore_2100   Err(SqliteFailure(Error { code: OutOfMemory, extended_code: 7 }, Some("out of memory"))), the copy has (rows, bytes) Err(SqliteFailure(Error { code: Unknown, extended_code: 1 }, Some("no such table: t")))
memory_backup_500   1526 MB
memory_restore_500  1527 MB
time_file_to_file   513 ms
```

`memory_…_500` is the most memory the process had resident while it copied a file of 500 MiB; `time_…` a copy of 1.5 million rows.

## Why a user would hit this

`backup` is how a program copies a database that is in use. One that has worked for years stops when the file reaches 2 GiB, and on a machine or in a container with little memory a much smaller file is enough to get the process killed.

## Suspected area

The backup module of `ox-rusqlite`: a step makes one image of the whole source in memory, which cannot be larger than SQLite's largest allocation.
