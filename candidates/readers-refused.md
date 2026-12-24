**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 3 × Defaults 1 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 6 variant hunt (the file locking that 0.2.23 brought)
**Refuted by a fresh agent:** attempted and failed (checked the probe, that no other lock can explain it, that the original had more chances to fail, the docs, and #221, #223, #230, #232, #234); what it found wrong in the text is corrected

On Linux, of two processes that only read the same file by read-only connections, one can get "database is locked" although nobody writes. With SQLite readers never keep each other out.

## Minimal reproduction

Two processes read an ordinary small table again and again, both by connections opened read-only and without `BEGIN`; one has `busy_timeout(Duration::ZERO)`, and its refusals are counted. They go on in rounds of 10 seconds until a read is refused, at most 80 seconds.

It is a race; it showed in both runs with ox-sqlite, in the first round: 186 of 126,111 reads and 119 of 124,788. The original ran all 80 seconds twice and refused none of 10.1 and 10.3 million reads. (That it reads faster is #223.)

Kept as `checks/6-file-locking/repro/readers-refused.sh`; the case `readers-refuse-each-other` of `checks/6-file-locking/probe/src/main.rs` is the whole program. It is built with rusqlite 0.43.0 over SQLite 3.55.0 and with ox-rusqlite without `byte_range_locks`. 

## Expected (original SQLite)

```
nobody writes; a reader was told "database is locked": false
```

## Actual (ox-sqlite)

```
nobody writes; a reader was told "database is locked": true
```

## Why a user would hit this

Several processes look things up in a file that nobody writes, and set no busy timeout since they expect no writer, or use the crate ox-sqlite directly, where it is 0 as in C. With the 5 seconds that rusqlite and ox-rusqlite set, the read should be tried again and only take a little longer; that was not measured. docs/ox-rusqlite.md says: "Processes with this crate read a file at the same time only if they opened it read-only." Both did.

## Suspected area

From reading `crates/ox-sqlite/src/crt/posix.rs`, not proven: to remove the link at the end of a read, `let_in` takes an exclusive lock of the whole file for a moment (`try_lock`). A reader that asks for its shared lock in that moment is refused. #221 is the same scene with another function, `foreign::guard`, and another error, which no busy timeout covers.
