**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 6 variant hunt (the file locking that 0.2.23 brought)
**Refuted by a fresh agent:** attempted and failed (checked what the probe renames, that the original rolls back for the right reason, the docs and the issues); what it found wrong in the text is corrected

On Linux, when a killed program's database is renamed together with its `-journal`, the changes of a transaction that was never committed stay in the file, and nobody is told.

## Minimal reproduction

A table with 500 rows, each with the text "committed". A program is killed in a transaction that sets the text to "never committed", after it has written a part of it to the file. `app.db` is renamed to `moved.db` and `app.db-journal` to `moved.db-journal`; the program opens `moved.db`. (The probe sets `PRAGMA cache_size=10`, so that 500 rows are enough to write to the file before the `COMMIT`. With the default cache it takes a larger transaction, or a kill during the `COMMIT`.)

Kept as `checks/6-file-locking/repro/moved-with-journal.sh`; the case `moved-with-journal-after-kill` of `checks/6-file-locking/probe/src/main.rs` is the whole program. It is built with rusqlite 0.43.0 over SQLite 3.55.0 and with ox-rusqlite without `byte_range_locks`. "The other program" is SQLite's own shell.

## Expected (original SQLite)

```
committed 500, never committed 0
```

## Actual (ox-sqlite)

```
committed 28, never committed 472
```

## Why a user would hit this

A person or a program sets a file aside after a crash, and takes its journal along, as SQLite's documentation asks for. With SQLite that works. Moving the whole folder, or all of `app.db*` under the old names, is not affected. docs/ox-rusqlite.md names `app.db-journal-ox` and says that it must not be deleted, but nothing on a database that gets another name. The journal is not lost: it is still at `app.db-journal-ox`.

## Suspected area

From reading `crates/ox-sqlite/src/crt/posix.rs`, not proven: `foreign::guard` finds the link at `moved.db-journal` and takes it for one of its own; `own_name` then looks for the journal at `moved.db-journal-ox`, which is not there, so there is nothing to roll back. A link without an `-ox` file can mean "killed without a transaction", "another process has the file and no journal now" or "the journal is somewhere else", and the code does not tell.
