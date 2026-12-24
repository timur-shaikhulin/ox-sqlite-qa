**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 6 variant hunt (the file locking that 0.2.23 brought)
**Refuted by a fresh agent:** attempted and failed (looked for luck in the original, a race, a documented exception, a duplicate, and code that puts the link back in time); what it found wrong in the text is corrected

On Linux, SQLite's own library is not kept out of a file that was empty when it first looked. If it commits while a transaction of a program with ox-rusqlite is open, that program's `COMMIT` overwrites it, without an error on either side.

## Minimal reproduction

1. `new-file-two-programs`: the program opens a new file, begins a transaction, makes a table and puts a row into it. SQLite's shell makes another table with a row in the same file and is told that this is committed. The program commits.
2. `empty-file-read-first`: the program opens a new file and reads `PRAGMA user_version`. The shell makes a table with one row. The program reads the row in a transaction; the shell adds 500 rows and is told that they are committed, although the file is not empty any more; the program adds one row and commits.

Kept as `checks/6-file-locking/repro/new-file.sh`; the cases `new-file-two-programs`, `empty-file-read-first` of `checks/6-file-locking/probe/src/main.rs` are the whole program. It is built with rusqlite 0.43.0 over SQLite 3.55.0 and with ox-rusqlite without `byte_range_locks`. "The other program" is SQLite's own shell.

## Expected (original SQLite)

```
[new-file-two-programs]
the COMMIT: ok
the other program was told that its rows are committed: false
and they are there: false
a commit was lost: false
[empty-file-read-first]
user_version 0
the other program: committed
this program reads in a transaction: 1
the other program was told that 500 rows are committed meanwhile: false
INSERT: 1
COMMIT: ok
a commit was lost: false
integrity_check: ok
```

## Actual (ox-sqlite)

```
[new-file-two-programs]
the COMMIT: ok
the other program was told that its rows are committed: true
and they are there: false
a commit was lost: true
[empty-file-read-first]
user_version 0
the other program: committed
this program reads in a transaction: 1
the other program was told that 500 rows are committed meanwhile: true
INSERT: 1
COMMIT: ok
a commit was lost: true
integrity_check: ok
```

## Why a user would hit this

A program and a tool in another language that share a file, at their first start: each makes its tables. With SQLite one of them waits or gets "database is locked". docs/ox-rusqlite.md says that other programs are kept out "while a connection uses a database", without an exception for an empty one.

## Suspected area

From reading `crates/ox-sqlite/src/crt/posix.rs`, not proven: SQLite deletes a journal that it finds beside a database without pages, and so it deletes the link. `State::keep_out` knows that ("where the database has no pages yet"), but looks again only at a lock to write. In the first case that is at `COMMIT`, in the second at the `INSERT`: the link is made again then, but the other program has committed by that time, and nobody checks that.
