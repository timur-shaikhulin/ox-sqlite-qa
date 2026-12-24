**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23)
**Found by check:** 6 variant hunt (the file locking that 0.2.23 brought)
**Refuted by a fresh agent:** attempted and failed (counted the bytes of all names, read `guard` and `own_name` for a way without the link, the docs and #182); what it found wrong in the text is corrected

On Linux, a database whose file name has 245 to 247 bytes cannot be written in the default journal mode: "unable to open database file".

## Minimal reproduction

Make a table in a file whose name has 244, 245 and 247 bytes.

Kept as `checks/6-file-locking/repro/long-name.sh`; the case `long-name` of `checks/6-file-locking/probe/src/main.rs` is the whole program. It is built with rusqlite 0.43.0 over SQLite 3.55.0 and with ox-rusqlite without `byte_range_locks`. 

## Expected (original SQLite)

```
a name of 244 bytes: ok
a name of 245 bytes: ok
a name of 247 bytes: ok
```

## Actual (ox-sqlite)

```
a name of 244 bytes: ok
a name of 245 bytes: error: unable to open database file
a name of 247 bytes: error: unable to open database file
```

## Why a user would hit this

Rarely: a name made from a title or a URL that happens to have one of these three lengths. With SQLite, 247 bytes are the most that leave room for `-journal`. docs/ox-rusqlite.md names `app.db-journal-ox`, but no limit for names.

## Suspected area

From reading `crates/ox-sqlite/src/crt/posix.rs`, not proven: the library's journal has 3 bytes more in its name (`-journal-ox`), over the 255 that Linux allows. The link itself can still be made, so the code does not fall back to working without one.
