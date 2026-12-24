**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 2 = 6 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 6 variant hunt (the file locking that 0.2.23 brought)
**Refuted by a fresh agent:** attempted and failed (walked through the interleavings of `guard` and `unguard`, checked whether the probe itself could remove the journal or take an error for a loss, the docs and #73); what it found wrong in the text is corrected

On Linux, after a kill in a transaction, processes that only read can delete the journal that is needed to repair the file. The half written transaction is then taken for good, without an error.

## Minimal reproduction

A table with 500 rows "committed"; a program is killed in a transaction that has written a part of its changes to the file. (The probe sets `PRAGMA cache_size=10`, so that 500 rows are enough to write to the file before the `COMMIT`. With the default cache it takes a larger transaction, or a kill during the `COMMIT`.) Two processes, started together, then try to read the file for 30 ms, each by a connection opened read-only: they may not repair the file, and get an error. Afterwards one connection that may write opens it. The case does this 100 times.

Most kills lose data here. In the CI run linked below, with rounds of the same kind for 120 seconds: ox-sqlite 2826 of 2914 kills and, in the second run, 2758 of 2863; the original none of 3131 and 3150. With six readers it was 599 of 2741, with three that read for 200 ms 276 of 486.

Kept as `checks/6-file-locking/repro/killed-then-readers.sh`; the case `killed-then-readers` of `checks/6-file-locking/probe/src/main.rs` is the whole program. It is built with rusqlite 0.43.0 over SQLite 3.55.0 and with ox-rusqlite without `byte_range_locks`. "The other program" is SQLite's own shell.

## Expected (original SQLite)

```
after 100 kills, committed rows were lost: false
```

## Actual (ox-sqlite)

```
after 100 kills, committed rows were lost: true
```

## Why a user would hit this

A service that writes is killed, and processes that show its data go on polling the file by read-only connections until the service is back; two of them begin at the same moment. Half of a transaction can then be in the data. (While the service has the file in use, such readers are refused unless it opens it with `vfs=unix`.) Committed rows are lost, so it is at least `likelihood:medium`.

## Suspected area

From reading `crates/ox-sqlite/src/crt/posix.rs`, not proven: the first reader that is alone ends its read, and `unguard` gives the journal its name `app.db-journal` back. Then two readers are in `foreign::guard` at once, since a lock to read is shared, and both find the journal there. The first gives it the name `-ox` and puts the link in its place; the second then removes the `-ox` file (`remove_file(&own)`), the only name the journal has by now, and gives that name to the link. Probably the same lack of a lock between processes is behind #221. #73 (closed, macOS) had a like effect from another cause.
