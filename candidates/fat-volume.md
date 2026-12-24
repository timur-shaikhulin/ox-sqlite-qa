**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 6 variant hunt (the file locking that 0.2.23 brought)
**Refuted by a fresh agent:** attempted and failed (looked for a mistake in the mount or the probe, a wrong "commit was lost", a documented exception and a duplicate); what it found wrong in the text is corrected

On Linux, on a file system without symbolic links, SQLite's own library is not kept out: it writes into the middle of a transaction of a program with ox-rusqlite. Its commit is lost, and that program's own `COMMIT` returns "disk I/O error" although its row is in the file.

## Minimal reproduction

A 64 MB FAT volume. The program makes a table with a row and begins a transaction with another row; SQLite's shell adds one more; the program commits.

Kept as `checks/6-file-locking/repro/fat-volume.sh`; the case `fat-volume` of `checks/6-file-locking/probe/src/main.rs` is the whole program. It is built with rusqlite 0.43.0 over SQLite 3.55.0 and with ox-rusqlite without `byte_range_locks`. "The other program" is SQLite's own shell.

## Expected (original SQLite)

```
COMMIT: ok
the other program was told that its row is committed: false
a commit was lost: false (first,mine)
```

## Actual (ox-sqlite)

```
COMMIT: error: disk I/O error
the other program was told that its row is committed: true
a commit was lost: true (first,mine)
```

## Why a user would hit this

A database on a USB stick or an SD card that another program opens at the same time. (exFAT has no symbolic links either; it was not tested.) docs/ox-rusqlite.md names two places where the link does not work, a folder your program may not write to and a program in another container, but not this one. A committed row is lost, so it is at least `likelihood:medium`.

## Suspected area

From reading `crates/ox-sqlite/src/crt/posix.rs`, not proven: `foreign::guard` gets an error from `symlink` (EPERM on FAT), and `State::guard` returns Ok, so the connection goes on without anything that keeps others out. Whether another program has a lock (`foreign::locks`) is asked only at the first lock of an ordinary connection.
