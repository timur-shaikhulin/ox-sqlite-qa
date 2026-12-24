**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 1 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Compared both rows with files.tsv (exact match). Checked for root (deny_writing ends the probe if the file is still writable; part.sh skips the case for root). Checked which step fails: only open, make_wal and attached() end with 'setup'; plain opens of the same kind pass elsewhere, so it is the ATTACH, whose schema read maps the index. map_index returns ENODEV without PROT_WRITE; in C the process's existing pShmNode is used again, and readonly_shm is only looked at when there is none. Checked the -shm limit (#28, #108: 'where that file cannot be made'), #31 and #65: neither a limit nor a duplicate.

## Minimal reproduction

Connection `a` has a WAL database open and has written to it. Then the database, its `-wal` and its `-shm` lose their write permission. A second connection of the same process, with another main database, attaches the file to read it. SQLite reads it. ox-sqlite fails with a disk I/O error.

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe. `rusqlite` is rusqlite 0.44 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. The original opens files with the VFS `unix`, as rusqlite's own build does; ox-rusqlite uses its default.

```rust
// a.db is a WAL database with t(x) and two rows; not run as root
let a = Connection::open("a.db")?;
a.execute("INSERT INTO t VALUES (9)", [])?;
// chmod 444 a.db a.db-wal a.db-shm

let m = Connection::open(":memory:")?;
m.execute("ATTACH 'a.db' AS x", [])?;
m.query_row("SELECT count(*) FROM x.t", [], |r| r.get::<_, i64>(0))?;
a.execute("INSERT INTO t VALUES (9)", [])?;
```

The other case, `shm_read_only_beside_writer`, leaves the permissions alone and attaches `file:a.db?readonly_shm=1`.

Kept as `checks/6-variant-hunt-4/repro/attach-wal-with-read-only-shm.sh`; it runs the cases `shm_not_writable_beside_writer` and `shm_read_only_beside_writer` of the check's probe.

## Expected (original SQLite)

The value of the original in each CI row (case, value): the first `INSERT` of `a`, the rows read through the attached database, the second `INSERT` of `a`.

```
shm_read_only_beside_writer	a=ok1 x=3 a=ok1
shm_not_writable_beside_writer	a=ok1 x=3 a=ok1
```

## Actual (ox-sqlite)

```
shm_read_only_beside_writer	exit=3 setup err(SystemIoFailure,5386) 
shm_not_writable_beside_writer	exit=3 setup err(SystemIoFailure,5386) 
```

5386 is `SQLITE_IOERR_SHMMAP`. The probe ends at the first step that fails and does not name it. By the code it is the `ATTACH`: the steps before it are ordinary reads and writes of a WAL database.

## Why a user would hit this

A service opens its database as root and then gives up its rights, or an administrator makes the files read-only while the program runs. Another connection of the program then attaches the database for a report. Both are rare, and `readonly_shm=1` is a parameter that hardly anyone uses.

The limit "a WAL database needs its `-shm` file; where it cannot be made, reads fail" does not say this: the `-shm` file is there, it can be read, and the process has it open for writing in the other connection.

## Suspected area

By the code: `map_index` in `crates/ox-sqlite/src/crt/posix.rs` refuses a map without `PROT_WRITE` (`ENODEV`). SQLite's `unixOpenSharedMemory` (`src/os_unix.c`) opens the `-shm` file to read only when it cannot open it for writing, and `unixShmMap` then maps it with `PROT_READ`; the refusal becomes `SQLITE_IOERR_SHMMAP`. The attached database is in another instance than `a`, so it opens the `-shm` file again. In SQLite the connections of a process share the one that is already open (`pInode->pShmNode`).

Related: #31 (closed, the same error 5386 for a WAL database opened read-only) and #28 (closed, a file open in one connection and attached to another). Their cases work now; what is left is an `-shm` file that the second connection may only read.
