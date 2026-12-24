**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 2 × Defaults 2 = 8 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 6 variant hunt (the file locking that 0.2.23 brought)
**Refuted by a fresh agent:** attempted and failed (checked that the readers overlap, that the original wins by its PENDING lock and not by luck, what the writer asks for in `os_lock`, the docs, and #56, #133, #166); what it found wrong in the text is corrected

On Linux, a write gets "database is locked" when its busy timeout ends, if the reads of other processes overlap so that there is hardly a moment without a reader. SQLite lets a writer that waits go first.

## Minimal reproduction

Two processes read by read-only connections, each for 300 ms at a time and without a pause between two reads, one beginning in the middle of the other's. A third has one row to insert, by the VFS `unix`, and rusqlite's 5 seconds to wait. With SQLite it is done as soon as the present reads have ended.

Kept as `checks/6-file-locking/repro/writer-beside-readers.sh`; the case `writer-beside-readers` of `checks/6-file-locking/probe/src/main.rs` is the whole program. It is built with rusqlite 0.43.0 over SQLite 3.55.0 and with ox-rusqlite without `byte_range_locks`. The readers are the same program.

## Expected (original SQLite)

```
INSERT: 1
```

## Actual (ox-sqlite)

```
INSERT: error: database is locked
```

## Why a user would hit this

One process collects data and two or more read it, with long reads: reports, exports, a page that streams its rows. docs/ox-rusqlite.md says that such a file "can be shared with other processes, by SQLite's own locks: open it read-only, or with the `unix` VFS". The feature `byte_range_locks` may help; it was not tested here. #56, #133 and #166 are the like between connections of one process.

## Suspected area

From reading `crates/ox-sqlite/src/crt/posix.rs`, not proven: a connection that can write asks for an exclusive lock of the whole file even to read, by one `try_lock`. When it is refused, nothing is left behind that a new reader in another process would see, as SQLite's PENDING byte is.
