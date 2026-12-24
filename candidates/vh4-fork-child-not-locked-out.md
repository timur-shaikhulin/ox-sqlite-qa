**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Compared both quotes with files.tsv (exact match; 2 runs per engine agree, else FLAKY). Read the probe: the parent is idle at fork, the child only uses its own new connection and leaves with _exit, so SQLite's fork rule is not broken. Checked the code (OFD locks on an inherited open file, kept/is_kept, instances()), C os_unix.c and pager.c, #41, the README, #108 and issue/comment texts for fork: no duplicate, and no limit that covers it (the docs promise that the other process is refused).

## Minimal reproduction

A process has a connection open that has read the file and is idle. It forks. The parent starts a write transaction. The child then opens the same file with a new connection of its own and writes. It does not touch the parent's connection. SQLite refuses the child with `SQLITE_BUSY`. In ox-sqlite the child's write succeeds, and the parent's `COMMIT` fails.

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe. `rusqlite` is rusqlite 0.44 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. The original opens files with the VFS `unix`, as rusqlite's own build does; ox-rusqlite uses its default (named `unix-excl`; since 0.2.16 such files are opened through the `unix` methods and kept for the process, `share_kept_files`).

```rust
extern "C" { fn fork() -> i32; fn _exit(code: i32) -> !; }

Connection::open("a.db")?.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1), (2);")?;
let a = Connection::open("a.db")?;
a.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;

if unsafe { fork() } == 0 {
    // the child: wait until the parent is in its transaction (the probe waits for a file)
    let c = Connection::open("a.db")?;
    c.busy_timeout(Duration::ZERO)?;
    let r = c.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (3); COMMIT");
    // (reports r)
    unsafe { _exit(0) }
}
a.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (4)")?;
// let the child go on, and wait for its end
a.execute_batch("COMMIT")?;
```

Kept as `checks/6-variant-hunt-4/repro/fork-child-not-locked-out.sh`; it runs the case `fork_child_opens_anew` of the check's probe.

## Expected (original SQLite)

The line is the case and its value: the rows the parent read, its `BEGIN IMMEDIATE; INSERT`, the child's transaction (and its exit status), the parent's `COMMIT`, then the number of rows and `integrity_check` in the parent.

```
fork_child_opens_anew	a=2 begin=ok child=err(DatabaseBusy,5),0 commit=ok 3 ok
```

## Actual (ox-sqlite)

```
fork_child_opens_anew	a=2 begin=ok child=ok,0 commit=err(SystemIoFailure,5898) 3 ok
```

5898 is `SQLITE_IOERR_DELETE_NOENT`. Two processes were in a write transaction on one file at the same time. The table had 2 rows, each process inserted one, and 3 are there at the end, so one of the two inserts is missing. The probe does not print which one. By the code it may be the child's, which was reported as done: the parent writes its page over the child's before it finds that its journal is gone. The file was not damaged in this run.

## Why a user would hit this

A server opens its database, reads its settings, and then forks its workers; each worker opens the database for itself. This needs `fork` without `exec`, which is rare in Rust programs. `std::process::Command` is not affected by this.

SQLite forbids using the parent's connection in the child (https://sqlite.org/howtocorrupt.html, the section on `fork`). That is not done here: the child opens its own.

The documented limit does not cover it. `docs/ox-rusqlite.md` says: "While a connection has a file open, another process (the `sqlite3` tool included) is refused it." Here the other process is not refused.

## Suspected area

By the code, not run separately, two things that a child inherits:

- `crates/ox-sqlite/src/crt/posix.rs`, `shared::State`: what this process has locked is kept in memory (`locks`, `kept`). The child has a copy of it, takes the file for its own (`is_kept`) and does not ask the system. Where it asks, on Linux the locks are `F_OFD_SETLK` locks. They belong to the open file, which parent and child share after a fork, so they do not conflict. SQLite's `os_unix.c` uses `F_SETLK`, whose locks belong to one process.
- `crates/ox-rusqlite/src/lib.rs`, `instances()`: a new connection in the child gets the instance the parent had open, with the parent's descriptors.

SQLite's own `unix-excl` VFS also remembers a lock of the process in memory (`bProcessLock` in `os_unix.c`), so it may have the same problem. It was not run here. It is not SQLite's default; ox-sqlite's own default has that name, but opens files another way (see above).

Related, but not the same: #41 (`fork` is refused with `ENOMEM` when several databases are open). Here one database is open and `fork` works.
