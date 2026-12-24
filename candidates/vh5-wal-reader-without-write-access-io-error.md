**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 2 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. A second reviewer checked that the probe does not run this as root, that "read or locked" cannot hide a 5386 from SQLite, and that both engines use the same VFS, compared the output with two CI runs, and searched the documents, #114 and #31 for this case. The bug stood.

## Minimal reproduction

A process has a WAL database open. Another process that may not write the files opens it to read. ox-sqlite does not let another process read such a file, and its documents say that the answer is "database is locked". The answer is "disk I/O error" (5386, `SQLITE_IOERR_SHMMAP`) instead.

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe. `rusqlite` is rusqlite 0.44 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. Both processes open the file with the VFS `unix` by name; ox-rusqlite's default VFS was not run.

```rust
// wal_reader_files_not_writable_other_process; not run as root
// a.db is a WAL database with t(x) and two rows
// the first process, which stays open:
let c = Connection::open("file:a.db?vfs=unix")?;
c.execute("INSERT INTO t(x) VALUES (9)", [])?;
// chmod 444 a.db a.db-wal a.db-shm

// the second process:
let r = Connection::open("file:a.db?vfs=unix")?;
r.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
```

The other case, `wal_reader_readonly_shm_other_process`, leaves the permissions alone, and the second process opens `file:a.db?vfs=unix&readonly_shm=1`.

Kept as `checks/6-variant-hunt-5/repro/wal-reader-without-write-access-io-error.sh`; it runs these two cases of the check's probe.

## Expected (original SQLite)

`reader` is the answer to the second process, `p` what the first one does: an `INSERT` before, an `INSERT` after, and its number of rows. The probe prints `read or locked` when the reader gets the 3 rows or "database is locked" (5), because ox-sqlite's documented limit is not what is compared. So the line does not show which of the two SQLite gave.

```
wal_reader_files_not_writable_other_process	ok reader=read or locked p=ok1,ok1,4
wal_reader_readonly_shm_other_process	ok reader=read or locked p=ok1,ok1,4
```

## Actual (ox-sqlite)

```
wal_reader_files_not_writable_other_process	ok reader=err(SystemIoFailure,5386) p=ok1,ok1,4
wal_reader_readonly_shm_other_process	ok reader=err(SystemIoFailure,5386) p=ok1,ok1,4
```

The first process is not disturbed. With files that the reader may write, the answer is a "busy" one, as documented (`wal_reader_other_process` and `wal_reader_mode_ro_other_process`: `err(DatabaseBusy,261)`).

## Why a user would hit this

A monitoring or report program runs as another user and may only read the database of a running service. That it is refused is documented. But "disk I/O error" looks like a broken disk or a damaged file, and a program that tries again on `SQLITE_BUSY` gives up here.

This is not what `docs/ox-rusqlite.md` promises: "While a connection has a file in use, another process (the `sqlite3` tool included) is refused it: "database is locked"." `README.md` says the same: "while it has the file in use, other processes get "database is locked"". The other sentence, about a `-shm` file that cannot be made, names `SQLITE_READONLY` and `SQLITE_CANTOPEN`, and here the `-shm` file is there.

## Suspected area

By the code, not run separately: `Use::part` in `crates/ox-sqlite/src/crt/posix.rs`. The reader can open the `-shm` file only to read. It gets the shared lock that says the index is in use, and then maps the index. `Use::part` answers `ENODEV` where the process has the file not open for writing, and SQLite's `unixShmMap` makes 5386 of that. A reader that can write the file comes further and is refused at a lock, which gives a "busy" code.

By the code, 0.2.16 (`65e28de`) gave the same error: its `map_index` refused every map that is only to read.

Related: #114 (closed) was the same error inside one process. Its two cases work now; what is left is the reader in another process. #31 (closed) had the same error for a file that nobody else has open.
