**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 1 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 6 variant hunt (the file locking that 0.2.23 brought)
**Refuted by a fresh agent:** attempted and failed (looked for a sentence in the docs that accepts it, for code under the feature that knows the link, and for a duplicate); what it found wrong in the text is corrected

On Linux, a database left with the link by a program with ox-rusqlite cannot be used by the same program built with the feature `byte_range_locks`: the first statement fails with "unable to open database file", each time.

## Minimal reproduction

A program built without the feature opens the file, reads, and ends by `process::exit`, so `app.db-journal` stays as a link. The program built with `byte_range_locks` opens the file and reads, twice.

Kept as `checks/6-file-locking/repro/other-build.sh`; the case `other-build-after-exit` of `checks/6-file-locking/probe/src/main.rs` is the whole program. It is built with rusqlite 0.43.0 over SQLite 3.55.0 and with ox-rusqlite without `byte_range_locks`. "The other build" is the same program with `byte_range_locks`; with rusqlite, which has no such feature, it is the same program again.

## Expected (original SQLite)

```
exit without an error: true
the other build reads: 500
the other build reads: 500
```

## Actual (ox-sqlite)

```
exit without an error: true
the other build reads: error: unable to open database file
the other build reads: error: unable to open database file
```

## Why a user would hit this

docs/ox-rusqlite.md advises this feature to those who share files with other programs, so they may turn it on after a first version without it. If the last run of that version was killed or ended by `process::exit`, the new one cannot use the file. The docs say that the link stays "until this crate opens the file and closes it again"; with the feature it does not go. The way out by hand that they give for other programs should help here too: rename `app.db-journal-ox` to `app.db-journal` if it is there, else delete `app.db-journal`.

## Suspected area

From reading `crates/ox-sqlite/src/crt/posix.rs`, not proven: the module `foreign`, the only code that knows the link, is left out with the feature.
