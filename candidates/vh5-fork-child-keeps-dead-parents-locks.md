**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. A second reviewer compared the outputs with two CI runs, looked in the probe for a use or close of the inherited connection in the child (there is none), checked that the locks in the code explain the result, and searched the documents and #111 and #41 for this case. The bug stood.

## Minimal reproduction

A process opens a database, forks, and ends without closing the connection. In the probe it ends by `_exit`; a crash or `kill -9` was not run. As long as the forked child lives, nobody can use the database: "database is locked". The child does not have to do anything with the database. In SQLite the locks end with the process that took them.

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe. `rusqlite` is rusqlite 0.44 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. The original opens files with the VFS `unix`, as rusqlite's own build does; ox-rusqlite uses its default, except in `orphan_beside_hot_journal`, where both name `unix`.

```rust
extern "C" { fn fork() -> i32; fn _exit(code: i32) -> !; }

// orphan_beside_next_process_delete; a.db has t(x) with two rows
// the first process:
let c = Connection::open("a.db")?;
c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
c.execute("INSERT INTO t(x) VALUES (9)", [])?;
if unsafe { fork() } == 0 {
    // the child: only waits, never touches the database
    std::thread::sleep(Duration::from_secs(30));
    unsafe { _exit(0) }
}
unsafe { _exit(0) } // the first process ends without closing

// then another process, not related to the child (the restarted program):
let c = Connection::open("a.db")?;
c.busy_timeout(Duration::ZERO)?;
c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
c.execute("INSERT INTO t(x) VALUES (9)", [])?;
```

The other cases:

| Case | What is different |
| --- | --- |
| `orphan_beside_next_process_wal` | the database is in WAL mode |
| `orphan_beside_hot_journal` | all processes use `vfs=unix`. The first one opens the database, forks, then begins a transaction, and ends after a large `UPDATE` but before `COMMIT`, so the next one has to roll its journal back. The transaction began after the `fork`, and its lock still outlives the process |
| `daemon_opens_anew_delete`, `daemon_opens_anew_wal` | there is no other process: after its parent has ended, the child opens the database with a new connection of its own. It does not use or close the connection it got from the parent |

Kept as `checks/6-variant-hunt-5/repro/fork-child-keeps-dead-parents-locks.sh`; it runs the case `orphan_beside_next_process_delete` and the four cases above of the check's probe.

## Expected (original SQLite)

Each line is a case and its value. `p` is the first process (rows read, result of its `INSERT`). `next` is the process that comes after it and `d` the child that opens anew: again the rows and the `INSERT`. `last` is what a new process sees when the child has ended too: the rows and `integrity_check`. In `orphan_beside_hot_journal` the values are the number of rows and their sum.

```
orphan_beside_next_process_delete	ok p=2,ok1 next=3,ok1 ended last=4,ok
orphan_beside_next_process_wal	ok p=2,ok1 next=3,ok1 ended last=4,ok
orphan_beside_hot_journal	ok p=300/300 ok next=300/300,ok ended last=300/300,ok
daemon_opens_anew_delete	ok p=2,ok1 d=3,ok1 last=4,ok
daemon_opens_anew_wal	ok p=2,ok1 d=3,ok1 last=4,ok
```

## Actual (ox-sqlite)

```
orphan_beside_next_process_delete	ok p=2,ok1 next=err(DatabaseBusy,5),err(DatabaseBusy,5) ended last=3,ok
orphan_beside_next_process_wal	ok p=2,ok1 next=err(DatabaseBusy,5),err(DatabaseBusy,5) ended last=3,ok
orphan_beside_hot_journal	ok p=300/300 ok next=err(DatabaseBusy,5),err(DatabaseBusy,5) ended last=300/300,ok
daemon_opens_anew_delete	ok p=2,ok1 d=err(DatabaseBusy,5),err(DatabaseBusy,5) last=3,ok
daemon_opens_anew_wal	ok p=2,ok1 d=err(DatabaseBusy,5),err(DatabaseBusy,5) last=3,ok
```

Reads and writes are both refused. When the child has ended, the database works again. No data is lost in these runs. The probe sets the busy timeout to 0, so waiting with a timeout was not tested; by the code it cannot help while the child lives.

In the same run there is no difference when the first process ends and nothing that it forked is left (`waiting_process_after_end`, `processes_in_turn_wal_without_closing`), or when it closes its connection properly while the child lives (`parent_closes_child_stays_delete`, `parent_closes_child_stays_wal`).

## Why a user would hit this

- A server forks a helper that has nothing to do with the database. The server ends without closing the database, and its supervisor starts it again. By the code a crash or a kill has the same effect. The new server cannot open its own database until somebody finds and ends the old helper.
- A program opens its database, forks to become a daemon, and opens the database anew in the child, as SQLite asks for.

This needs `fork` without `exec`, which is rare in Rust programs. A program started with `std::process::Command` gets none of the database's files (`started_program_inherits_nothing`, no difference).

SQLite forbids using the parent's connection in the child (https://sqlite.org/howtocorrupt.html, the section on `fork`). That is not done here. Closing the inherited connection in the child, which SQLite forbids too, is not part of this issue.

The documented limit does not cover it. `docs/ox-rusqlite.md` says: "While a connection has a file in use, another process (the `sqlite3` tool included) is refused it". Here the process that had the connection is gone. For `vfs=unix` the same text promises more: "A file that is not in WAL mode can be shared with other processes, by SQLite's own locks". `orphan_beside_hot_journal` is such a file.

## Suspected area

By the code, not run separately: `State::os_lock` in `crates/ox-sqlite/src/crt/posix.rs`. On Linux it takes `F_OFD_SETLK` locks. They belong to the open file, which parent and child share after a `fork`, and last until every copy of the descriptor is closed. SQLite's `os_unix.c` uses `F_SETLK`, whose locks belong to one process and end with it.

By the code, 0.2.16 (`65e28de`) behaved the same in the three `orphan_*` cases: it used the same kind of lock. The two `daemon_*` cases look new since the fix of #111. In 0.2.16 a new connection in the child took over the parent's state of the file and asked the system for no lock. Now the child has a state of its own and opens the file again, and its locks conflict with those of the inherited descriptor. This was not run on 0.2.16.

Related, but not the same: #111 (closed), where a child was not locked out although its parent was alive and writing. Here the parent is dead and the lock stays. #41 (accepted) is about `fork` itself being refused.
