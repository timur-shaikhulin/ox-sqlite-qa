**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 3 × Defaults 2 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 8 real projects (imessage-exporter: 5 of its tests fail now and then, all with this error)
**Refuted by a fresh agent:** attempted and failed (compared every number with the logs, looked for a harness fault, followed `guard` and the pager to code 776, searched the docs and the issues); it corrected the run numbers and the wording

## Minimal reproduction

Linux. A database in the default journal mode that nobody writes to; four processes read it, each by connections opened read-only. Every 2 ms each of them opens the file, reads and closes it, all at the same moment:

```rust
fn read_only() -> rusqlite::Result<i64> {
    let db = Connection::open_with_flags("app.db", OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.query_row("SELECT count(*) FROM t", [], |r| r.get(0))
}
```

The whole program is `checks/8-real-projects/repro/read_only_processes.rs`; `read-only-processes.sh` beside it builds it with rusqlite 0.43.0 and with ox-rusqlite and runs both.

## Expected (original SQLite)

```
4 processes, 10000 reads each; errors: {}
```

## Actual (ox-sqlite)

```
4 processes, 10000 reads each; errors: {"attempt to write a readonly database"}
```

2519 and 2786 of the 40,000 reads failed in two runs, none with the original (CI run 51678695949). It needs a moment when no process reads and two begin at once: where 8 processes read in a tight loop, so that the link is nearly always there, none of 38,773 reads failed (run 51676495019).

## Why a user would hit this

A command-line tool that opens a file read-only and is started several times at once (`xargs -P`, a build, tests by cargo-nextest), or worker processes that look things up in a file that comes with the program. docs/ox-rusqlite.md says of this very case: "Processes with this crate read a file at the same time only if they opened it read-only." The error is not "database is locked", so the busy timeout does not apply, and a program that tries again only on SQLITE_BUSY gives up.

Many of imessage-exporter's tests, each in a process of its own (cargo-nextest), open the same file read-only. Nothing makes them start together, and yet 5 of its 1086 tests failed in one of two rounds with oxlift 0.2.23, all with this error (extended code 776, SQLITE_READONLY_ROLLBACK; run 51673859205). With the feature `byte_range_locks` (run 51676546183), and with 0.2.22, all had the original's results in both rounds.

## Suspected area

`foreign::guard` in `crates/ox-sqlite/src/crt/posix.rs`. From reading the code: it asks first whether the link is there (`is_guard`: no), then whether something else has the journal's name (`symlink_metadata`: yes). If another process has made its link between the two, that link is taken for a journal that a crash has left, and gets the name `app.db-journal-ox` as the library's own. Readers then find a journal that must be rolled back, which a read-only connection may not do. A folder left by killed readers had both names as links to `././.` in CI run 51676495019.
