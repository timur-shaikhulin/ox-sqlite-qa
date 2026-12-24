**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 1 = 2 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. A second reviewer checked that both engines run with the same limit and that the count of descriptors in the code fits the result, compared the output with two CI runs, and searched the documents and #110 for this case. The bug stood.

## Minimal reproduction

Many connections of one process, each with a main database of its own, attach the same WAL database. Run with `ulimit -n 256`. SQLite had all 100 connections of the test open. ox-rusqlite stops after 83: "unable to open database file" (14).

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe. `rusqlite` is rusqlite 0.44 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. The original opens files with the VFS `unix`, as rusqlite's own build does; ox-rusqlite uses its default.

```rust
// a.db is a WAL database with t(x) and two rows
let mut all = Vec::new();
for _ in 0..100 {
    let m = Connection::open(":memory:")?;
    m.execute("ATTACH 'a.db' AS x", [])?;
    m.query_row("SELECT count(*) FROM x.t", [], |r| r.get::<_, i64>(0))?;
    all.push(m);
}
```

Kept as `checks/6-variant-hunt-5/repro/attached-wal-more-descriptors.sh`; it runs the case `descriptors_attached_wal_many` of the check's probe.

## Expected (original SQLite)

The number of connections that attached the file and read its rows, then the error that stopped the loop, if there was one.

```
descriptors_attached_wal_many	ok 100 worked 
```

## Actual (ox-sqlite)

```
descriptors_attached_wal_many	ok 83 worked err(CannotOpen,14)
```

The loop ends at 100, so 100 is not SQLite's limit. The probe does not count descriptors. By the code ox-rusqlite needs 3 for each connection, 249 for 83, close to the limit of 256. SQLite needs 2, so it would reach about 126. The error is the one SQLite gives too when descriptors run out.

## Why a user would hit this

A program keeps one in-memory database for each user or job and attaches the same shared WAL database to all of them. With the limit of 256 that this case sets, it can have fewer of them at a time than with SQLite. With a limit of 1024 it would take over 300 such connections, by the same arithmetic. Connections that have the file as their main database are not what this case tests.

No document names a limit on this. `docs/ox-rusqlite.md` says that in-memory databases "have instances of their own", which explains the cost but does not announce it.

## Suspected area

By the code, not run separately: SQLite's connections of one process share one descriptor of the `-shm` file (`pInode->pShmNode` in `src/os_unix.c`), so each more connection to a WAL database needs two, for the database and the log. In ox-sqlite each in-memory connection has an instance of its own, and each instance opens the `-shm` file again, although the process has it open already (`shared::Use::new` in `crates/ox-sqlite/src/crt/posix.rs` uses the one that is there for the locks).

By the code, 0.2.16 (`65e28de`) needed at least as many: each instance opened the same files, and the first one a second descriptor for each file that it locked.

Related: #110 (closed), twice SQLite's descriptors for each open database. For one connection per database that is repaired. What is left is one more for each further connection that attaches the same WAL file.
