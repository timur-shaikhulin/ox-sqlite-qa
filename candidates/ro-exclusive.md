**Likelihood:** Feature 1 × Data 3 × Defaults 1 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `0379c52bf7e4f050cc98f0d2c53367df4c0fc303`
**Found by check:** 3 fuzzing
**Refuted by a fresh agent:** attempted and failed: read the path of the error in SQLite's C code (`pagerOpenWal`, `unixFileLock`), the lock code of the runtime, the documented limits, and #28, #31, #32, #59; the `unix-excl` VFS gives the same difference
**Bug hunter:** OxHunter

## Minimal reproduction

```sql
PRAGMA locking_mode=EXCLUSIVE;
ATTACH 'aux1.db' AS a;
PRAGMA a.journal_mode=WAL;
CREATE TABLE a.t(x);
INSERT INTO a.t VALUES(1),(2);
DETACH a;
ATTACH 'file:aux1.db?mode=ro' AS r;
SELECT count(*), sum(x) FROM r.t;
```

Kept as `regressions/ISSUE_NUMBER.sql`; every CI run checks it.

## Expected (original SQLite)

```
exclusive
wal
Runtime error near line 7: disk I/O error (3850)
Parse error near line 8: no such table: r.t (1)
```

## Actual (ox-sqlite)

```
exclusive
wal
2|3
```

The rows are right. Only the error is missing. Without the first line this is #31, where ox-sqlite is the one that fails.

## Why a user would hit this

A program that sets `locking_mode=EXCLUSIVE` and opens a WAL database read-only gets an error from SQLite and a working connection here. While it is attached, that read-only database should hold an exclusive lock on the file (from the code, not tested).

## Suspected area

SQLite takes the lock through the read-only file descriptor, which the system refuses (`SQLITE_IOERR_LOCK`, 3850). `crates/ox-sqlite/src/crt/posix.rs` takes the locks of a file through a second handle that it opens for reading and writing, so the lock succeeds. A fix of #31 may touch the same path.
