**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 1 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. A second reviewer checked in the code that SQLite's write is no accident of timing and that the refused statement is the `INSERT`, compared the output with two CI runs, and searched the documents and #114 for this case. The bug stood.

## Minimal reproduction

Connection `a` has a WAL database open. A second connection of the same process, with another main database, attaches the file with `readonly_shm=1` and inserts a row. SQLite stores the row. ox-sqlite refuses it: "attempt to write a readonly database" (8, `SQLITE_READONLY`).

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe. `rusqlite` is rusqlite 0.44 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. The original opens files with the VFS `unix`, as rusqlite's own build does; ox-rusqlite uses its default.

```rust
// a.db is a WAL database with t(x) and two rows
let a = Connection::open("a.db")?;
a.execute("INSERT INTO t(x) VALUES (9)", [])?;

let m = Connection::open(":memory:")?;
m.execute("ATTACH 'file:a.db?readonly_shm=1' AS x", [])?;
m.query_row("SELECT count(*) FROM x.t", [], |r| r.get::<_, i64>(0))?;
m.execute_batch("INSERT INTO x.t VALUES (5)")?;
a.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
```

Kept as `checks/6-variant-hunt-5/repro/readonly-shm-attach-refuses-writes.sh`; it runs the case `readonly_shm_beside_writer_writes` of the check's probe.

## Expected (original SQLite)

The line is the case and its value: the `INSERT` of `a`, the rows `m` reads, the `INSERT` of `m`, and the rows `a` then sees.

```
readonly_shm_beside_writer_writes	ok ok1 3 ok 4
```

## Actual (ox-sqlite)

```
readonly_shm_beside_writer_writes	ok ok1 3 err(ReadOnly,8) 3
```

The refusal is reported, so no write is lost silently.

## Why a user would hit this

Hardly anyone will. `readonly_shm=1` is a parameter that few programs use, and one that asks for it seldom wants to write. It matters where one connection string is used for all of a program's connections: in SQLite the parameter only counts for the first connection of the process that opens the index.

For fairness: a program that asks for `readonly_shm=1` and is refused a write arguably gets what it asked for. The difference rests on how SQLite is built; no document was found that promises it.

## Suspected area

By the code, not run separately: SQLite's `unixOpenSharedMemory` (`src/os_unix.c`) looks at `readonly_shm` only when the process has the index not open yet; otherwise it uses the one that is there (`pInode->pShmNode`), which `a` has opened for writing. In ox-sqlite the attached file is in another instance than `a`, with an `unixShmNode` of its own. So the parameter counts again, the index is opened only to read, and `wal.c` then refuses to write (`WAL_SHM_RDONLY`).

By the code, 0.2.16 (`65e28de`) did not come this far: there the `ATTACH` itself failed with 5386, which was #114 (closed). Its fix made reading work, which was all that its cases did; writing through such an attached file still differs.
