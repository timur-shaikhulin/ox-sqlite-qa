**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 6 variant hunt (the file locking that 0.2.23 brought)
**Refuted by a fresh agent:** attempted and failed (traced both cases through the probe, `guard`, `own_name` and `unguard`, looked for luck on the original's side, for a sentence in the docs that accepts it and for a duplicate); what it found wrong in the text is corrected

On Linux, a journal that a killed program has left as `app.db-journal-ox` is rolled back into another file that is called `app.db` later. In the first case a restored backup is damaged, although `app.db`, `app.db-journal`, `app.db-wal` and `app.db-shm` had been removed; in the second a file is emptied in which another program has committed rows. Opening the file gives no error.

## Minimal reproduction

1. `backup-restored-after-kill`: a table with 500 rows of "monday" is copied to `backup.db`; the program writes "sunday" and is killed in a transaction that has already written to the file. `app.db`, `-journal`, `-wal` and `-shm` are removed, `backup.db` is copied to `app.db`, and the program opens it. (The probe sets `PRAGMA cache_size=10`, so that 500 rows are enough to write to the file before the `COMMIT`. With the default cache it takes a larger transaction, or a kill during the `COMMIT`.)
2. `killed-while-new`: the program is killed in the first transaction of a new file, with `synchronous=OFF`. (With the default it must be killed after the journal is synced.) SQLite's shell then makes a table with two rows in the file. It finds a database without pages and removes the link, as it does with an old journal; the `-ox` file stays. Then the program opens the file.

Kept as `checks/6-file-locking/repro/leftover-journal.sh`; the cases `backup-restored-after-kill`, `killed-while-new` of `checks/6-file-locking/probe/src/main.rs` are the whole program. It is built with rusqlite 0.43.0 over SQLite 3.55.0 and with ox-rusqlite without `byte_range_locks`. "The other program" is SQLite's own shell.

## Expected (original SQLite)

```
[backup-restored-after-kill]
the backup has 500 rows of monday; in the file: monday 500, sunday 0
integrity_check: ok
the file is the backup: true
[killed-while-new]
the other program: 2
this program: 2
the other program: 2
```

## Actual (ox-sqlite)

```
[backup-restored-after-kill]
the backup has 500 rows of monday; in the file: monday 24, sunday 476
integrity_check: *** in database main ***
Tree 2 page 2 cell 123: Rowid 496 out of order
... (100 such lines)
the file is the backup: false
[killed-while-new]
the other program: 2
this program: error: no such table: t
the other program: Parse error near line 1: no such table: t (1)
```

## Why a user would hit this

A program or the machine crashes, and the file is replaced by its backup, by hand or by the program itself, with the files removed that SQLite is known to put beside a database. docs/ox-rusqlite.md says of `app.db-journal-ox` "Do not delete [it]: it may be needed to repair the file, as any SQLite journal"; it does not say that it can damage the file that replaces that one.

## Suspected area

From reading `crates/ox-sqlite/src/crt/posix.rs`, not proven: `foreign::guard` only makes the link where nothing has the journal's name; it does not look whether an `-ox` file is there already. `own_name` then sends the engine to that old file, and it counts as a hot journal. (An `-ox` file without a link is not always one of a file that is gone: a kill between `hard_link` and `rename` in `guard`, or a user who removed only the link, leave it too. Deleting it blindly could lose a journal that is needed.)
