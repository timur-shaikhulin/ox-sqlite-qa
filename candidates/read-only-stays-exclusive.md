**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 3 × Defaults 2 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 6 variant hunt (the file locking that 0.2.23 brought)
**Refuted by a fresh agent:** attempted and failed (followed the probe's steps through `open64`, `close`, `keep_for`, `unkeep` and `os_lock`, the docs, `excl.rs` and #59, #207, #216, #221; it found another cause than the first draft had); what it found wrong in the text is corrected

On Linux, after a connection that writes is closed, a read-only connection of the same process that was opened beside it goes on keeping other processes out ("database is locked"), also while it is idle, until it is closed too.

## Minimal reproduction

First a read-only connection reads, and another process reads by a read-only connection: both work. Then the program opens a connection that writes, changes the rows, opens a read-only connection beside it and closes the first one. The other process tries to read again, with rusqlite's 5 seconds to wait, while this one does nothing.

Kept as `checks/6-file-locking/repro/read-only-stays-exclusive.sh`; the case `read-only-after-migration` of `checks/6-file-locking/probe/src/main.rs` is the whole program. It is built with rusqlite 0.43.0 over SQLite 3.55.0 and with ox-rusqlite without `byte_range_locks`. The other process is the same program, by a read-only connection.

## Expected (original SQLite)

```
read-only alone: 500, another process that reads: 500
read-only, one that writes was closed: 500, another process that reads: 500
```

## Actual (ox-sqlite)

```
read-only alone: 500, another process that reads: 500
read-only, one that writes was closed: 500, another process that reads: error: database is locked
```

## Why a user would hit this

A program brings its tables up to date at the start and opens its read-only connections, or a pool of them, before the connection that wrote is dropped at the end of its scope; it works read-only from then on, in several processes. docs/ox-rusqlite.md asks to "have no other connection of your process use it in the default way at the same time", and there is none any more. If the first connection is closed before the read-only one is opened, all is well.

## Suspected area

From reading `crates/ox-sqlite/src/crt/posix.rs`, not proven: a descriptor opened by the default VFS is in `kept_fds`, a read-only one too, and `open64` gives it the state of the connection that writes. When that one is closed, `close` still finds a kept descriptor of the file and does not call `unkeep`, so the exclusive lock stays. Besides, `State.writable` is never set back.
