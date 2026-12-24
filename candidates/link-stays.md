**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 3 × Defaults 3 = 18 (`likelihood:high`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 6 variant hunt (the file locking that 0.2.23 brought)
**Refuted by a fresh agent:** attempted and failed (compared each case with the log, followed `guard`, `let_in` and `Drop for Use`, searched the docs and #28, #163, #207, #212 to #217); what it found wrong in the text is corrected

On Linux, the link at `app.db-journal` stays although no program was killed. SQLite's shell then gets "unable to open database file", or "attempt to write a readonly database" when it opens the file read-only, until a program with ox-rusqlite uses the file and closes it.

## Minimal reproduction

1. `exit-without-close`: a program opens the file in the ordinary way, only reads, and ends by `std::process::exit(0)` with the connection still open, as one in a `static` always is.
2. `folder-renamed`: the program makes its database in the folder `new`, renames the folder to `data`, and closes the connection.
3. `readers-of-two-users`: two processes read a file at the same time, both opened read-only, the second as a user who may not write to the folder. The second ends its read last. Both end well.

Kept as `checks/6-file-locking/repro/link-stays.sh`; the cases `exit-without-close`, `folder-renamed`, `readers-of-two-users` of `checks/6-file-locking/probe/src/main.rs` are the whole program. It is built with rusqlite 0.43.0 over SQLite 3.55.0 and with ox-rusqlite without `byte_range_locks`. "The other program" is SQLite's own shell.

## Expected (original SQLite)

```
[exit-without-close]
exit without an error: true
app.db-journal is left: false
the other program: 500
the other program, read-only: 500
[folder-renamed]
closed; data/app.db-journal is left: false
the other program: 1
[readers-of-two-users]
ended well: true
ended well: true
app.db-journal is left: false
the other program: 500
```

## Actual (ox-sqlite)

```
[exit-without-close]
exit without an error: true
app.db-journal is left: true
the other program: Parse error near line 1: unable to open database file (14)
the other program, read-only: Parse error near line 1: attempt to write a readonly database (776)
[folder-renamed]
closed; data/app.db-journal is left: true
the other program: Parse error near line 1: unable to open database file (14)
[readers-of-two-users]
ended well: true
ended well: true
app.db-journal is left: true
the other program: Parse error near line 1: unable to open database file (14)
```

## Why a user would hit this

A connection in a `static` (`LazyLock<Mutex<Connection>>`, `OnceLock`) is never dropped, and `process::exit` drops nothing. After such a program has ended in the ordinary way, its user cannot look at the file with `sqlite3`. The likelihood is that of this first case; the other two alone are 1 × 3 × 3 = 9. No data is lost.

docs/ox-rusqlite.md announces the effect, and the way out by hand, for a kill only: "If your program is killed, the link stays, until this crate opens the file and closes it again." It says nothing on a normal end, a renamed folder or two users.

## Suspected area

From reading `crates/ox-sqlite/src/crt/posix.rs`, not proven: `foreign::unguard` is called from `State::let_in` only: when the last lock is given back, for an ordinary connection when it is dropped. Its path is the one of the first lock (`self.guard`), which is wrong after a rename. In the third case the first process gives its lock back while the second still reads, so it must leave the link to that one, which may not remove it; the error is dropped, and nothing makes the first try again.
