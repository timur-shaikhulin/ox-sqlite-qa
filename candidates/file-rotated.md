**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 6 variant hunt (the file locking that 0.2.23 brought)
**Refuted by a fresh agent:** attempted and failed (followed both connections through `guard`, `let_in`, `unguard` and `own_name`, looked for a race, the docs, #28, #207 and #216); what it found wrong in the text is corrected

On Linux, when a program renames its database, opens a new one under the old name and then closes the old connection while a transaction is open on the new one, that transaction fails: "disk I/O error" at `COMMIT`.

## Minimal reproduction

A connection to `app.db`; the file is renamed to `app.1.db`; a second connection makes a new `app.db` and begins a transaction. The first connection, which does nothing more, is closed, then the second commits.

Kept as `checks/6-file-locking/repro/file-rotated.sh`; the case `file-rotated` of `checks/6-file-locking/probe/src/main.rs` is the whole program. It is built with rusqlite 0.43.0 over SQLite 3.55.0 and with ox-rusqlite without `byte_range_locks`. Everything is in one process.

## Expected (original SQLite)

```
new file: ok
BEGIN; INSERT: ok
the old one is closed; COMMIT: ok
rows: 2
app.db-journal is left: false
```

## Actual (ox-sqlite)

```
new file: ok
BEGIN; INSERT: ok
the old one is closed; COMMIT: error: disk I/O error
rows: 1
app.db-journal is left: false
```

## Why a user would hit this

A log, a cache or a queue that begins a new file each day: the file is renamed, the new one opened, and the old connection closed when its last user has finished. It fails if a transaction is open on the new file at that moment. SQLite's documentation warns of renaming an open database; closing an idle connection does no harm there.

## Suspected area

From reading `crates/ox-sqlite/src/crt/posix.rs`, not proven: both connections have the same path for their link (`State::guard` keeps the one of the first lock). When the first is closed, `let_in` has the old file for itself and calls `unguard` for that path, without asking whether another `State` has it: the new database's journal `app.db-journal-ox` gets the name `app.db-journal`. `COMMIT` does not find it to delete it. If the new connection has no transaction at that moment, only the link goes (from reading, not run). Related: #207 and #216, on WAL databases.
