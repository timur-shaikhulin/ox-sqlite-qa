**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 2 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. A second reviewer looked for a mistake in the probe (the same case with another file works on both engines), compared the output with two CI runs, followed the wait in the code, and asked whether POSIX leaves this undefined (see "For fairness" below). The bug stood.

## Minimal reproduction

A thread is in a query on `a.db` when another thread forks. The child opens the same file with a new connection of its own. In SQLite this works at once. In ox-rusqlite the child gives no answer, not even in the 20 s after the parent's query has ended.

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe. `rusqlite` is rusqlite 0.44 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. Both open the file with the VFS `unix` by name. The database is not in WAL mode.

```rust
extern "C" { fn fork() -> i32; fn _exit(code: i32) -> !; }

// a.db has t(x) with two rows
let c = Connection::open("file:a.db?vfs=unix")?;
// slow() sleeps 3 s and returns 7
let t = std::thread::spawn(move || c.query_row("SELECT slow()", [], |r| r.get::<_, i64>(0)));
// when slow() is running:
if unsafe { fork() } == 0 {
    let mine = Connection::open("file:a.db?vfs=unix")?;
    mine.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
    mine.execute("INSERT INTO t(x) VALUES (9)", [])?;
    // (reports the results)
    unsafe { _exit(0) }
}
t.join(); // 7, after 3 s; then the parent waits 20 s for the child's report
```

Kept as `checks/6-variant-hunt-5/repro/fork-during-call-child-open-hangs.sh`; it runs the case `fork_beside_running_call_same_file` of the check's probe.

## Expected (original SQLite)

The line is the case and its value: the rows the parent read before, the result of the slow query, the child's rows and `INSERT`, and at the end the rows and `integrity_check` in a new process.

```
fork_beside_running_call_same_file	ok 2 slow=7 child=2,ok1 last=3,ok
```

## Actual (ox-sqlite)

```
fork_beside_running_call_same_file	ok 2 slow=7 child=no answer in 20 s last=2,ok
```

The 20 s begin when the slow query has ended: the parent joins its thread first. Then the probe ends the child. CI shows only these 20 s; by the code the child would wait for ever. The query holds no lock on the file, so nothing in SQLite's rules keeps the child out. If the child opens another file, there is no difference (`fork_beside_running_call_other_file`).

## Why a user would hit this

A server with several threads uses its database and forks a worker at that moment; the worker opens the database for itself. Whether it hangs depends on whether a query runs just then, so it would show up now and then only. This needs `fork` without `exec`, which is rare in Rust programs.

For fairness: POSIX promises very little to the child of a process with several threads (only async-signal-safe functions until `exec`), so such a program relies on what its system does. SQLite's C has mutexes of its own, which another thread may hold for a moment at the `fork`, so it is not safe by design either. Here it answered in every run. ox-sqlite's own code means to handle this moment: for the tables in `posix.rs` a comment says "another thread may have had one locked at the fork, for ever then".

No document names this as a limit. "Connections take turns" in `docs/ox-rusqlite.md` says that a call holds the instance "for the call". Here the call has ended and the child still waits.

## Suspected area

By the code, not run separately: `instances()` and `Connection::open_c_only` in `crates/ox-rusqlite/src/lib.rs`. A new connection joins the instance that the process already has for the file. The child has a copy of that list, finds the parent's instance in it, and waits for the instance's mutex in `borrow_mut` and `wait_in_line`. The mutex was locked at the fork by a thread that does not exist in the child, so nobody unlocks it. The busy timeout does not apply to this wait. The example names `vfs=unix`; the list does not depend on the VFS, so the default should do the same, but this was not run.

By the code, 0.2.16 (`65e28de`) did the same: `open_c_only` took the instance from the same list and waited for the same mutex.

Related, but not the same: #111 (closed) gave the child tables of its own in the engine's runtime, but not in ox-rusqlite. #134 (accepted) is a callback that waits for another thread of the same process.
