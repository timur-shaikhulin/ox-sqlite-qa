**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 3 × Defaults 2 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 6 variant hunt (the file locking that 0.2.23 brought)
**Refuted by a fresh agent:** attempted and failed (checked that a refused insert is never counted, that a leftover journal alone cannot explain so many rows, that the original is measured in the same way, the docs, and #221 to #234); what it found wrong in the text is corrected

On Linux, while ox-rusqlite reads a file by a read-only connection, commits that a program with SQLite's own library makes to it can be undone. The writer got no error for those rows and has read them back; nothing reports the loss, and `integrity_check` is ok.

## Minimal reproduction

Two processes read `app.db` again and again for 10 seconds, each by a connection opened read-only. Beside them SQLite's shell is started once for each row, about 5,000 times; it inserts one row and reads it back in a second statement. A row counts as committed only if the shell printed it and nothing else. At the end the committed rows are looked up.

It is a race; it showed in both runs of the case with ox-sqlite and in none with the original:

| | committed | of those, gone at the end |
|---|--:|--:|
| original, two runs | 4073, 4194 | 0, 0 |
| ox-sqlite, two runs | 2892, 2652 | 23, 7 |

With ox-sqlite the shell is refused more often as well. That is documented and not meant here.

Kept as `checks/6-file-locking/repro/writer-loses-commits.sh`; the case `readers-beside-other-writer` of `checks/6-file-locking/probe/src/main.rs` is the whole program. It is built with rusqlite 0.43.0 over SQLite 3.55.0 and with ox-rusqlite without `byte_range_locks`. "SQLite's shell" is `ci/qa-shell` linked with the original library, with its default settings.

## Expected (original SQLite)

```
the other program committed rows: true; some of them are gone: false
integrity_check: ok
```

## Actual (ox-sqlite)

```
the other program committed rows: true; some of them are gone: true
integrity_check: ok
```

## Why a user would hit this

A service, a cron job or the `sqlite3` tool writes to a file with SQLite's library, in the default journal mode; a dashboard or a status command built with ox-rusqlite opens the file read-only and polls it. docs/ox-rusqlite.md offers just that: such a file "can be shared with other processes, by SQLite's own locks: open it read-only, or with the `unix` VFS". The probe reads and writes much more densely than most programs do, so there it is rarer, but nobody would notice it. Committed rows are lost, so it is at least `likelihood:medium`.

## Suspected area

From reading `crates/ox-sqlite/src/crt/posix.rs`, not proven: `foreign::guard` of a reader finds the `app.db-journal` that the writer has just made, takes it for one that a killed program left, names it `app.db-journal-ox` and puts the link in its place. The writer goes on by its open file and commits by deleting `app.db-journal`, which is now the link: its journal survives as `-ox`. The reader's second look at `/proc/locks` comes only after that. Later `unguard` gives the old journal its name back, and the next program that may write rolls it back. #221 comes from the same function (there a link is taken for a journal), #227 and #229 are other ways to lose the other program's commits.
