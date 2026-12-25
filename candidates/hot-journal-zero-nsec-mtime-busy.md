**Likelihood:** Feature 1 × Data 2 × Defaults 1 = 2 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `6619cd639222f28f083f9596abca1855761ed81d`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (checked determinism across both CI runs, `part.sh`/`ci/build_orig.sh`/`ci/versions.env` build parity, `README.md` and `docs/ox-rusqlite.md`, all 203 open/closed issues, and `foreign::stamp`/`Guard::take` timings against CI logs)

## Minimal reproduction

A process using SQLite's C library spills uncommitted pages to `app.db` (`PRAGMA cache_size=5; BEGIN; UPDATE ...`) and is killed with `SIGKILL`, leaving `app.db` and a hot journal `app.db-journal`. The database file's modification time has `mtime_nsec == 0` at the current whole second (as on filesystems with 1–2 second timestamp granularity such as FAT/ext2/NFSv3, or after `touch -d @SEC app.db`). Immediately after, `ox-rusqlite` (default features, without `byte_range_locks`) opens `app.db`, sets `busy_timeout(Duration::ZERO)`, and runs `SELECT count(*) FROM t WHERE v='committed'`.

Kept as `checks/6-folder-and-byte-locks/repro/hot-journal-zero-nsec-mtime-busy.sh`; the case `fld_mtime_zero_nsec_recent_hot_journal_zero_busy` in `checks/6-folder-and-byte-locks/linux/probe/src/folder_locks.rs` is the self-contained differential reproduction against `rusqlite 0.44.0` linked to original SQLite `3.55.0`.

## Expected (original SQLite)

```
r=301
```

## Actual (ox-sqlite)

```
r=err(5)
```

(`SQLITE_BUSY` / extended code `5`, `"database is locked"`.)

## Why a user would hit this

When a database with a whole-second modification timestamp (e.g., on a filesystem with 1-second or 2-second mtime resolution such as FAT/vfat, or when a crashed database+journal archive is extracted right before opening) has a hot journal from another SQLite program, opening it in `ox-rusqlite` with `busy_timeout(0)` fails with `SQLITE_BUSY` (`5`) for ~2 seconds instead of rolling back the hot journal immediately, even though no process holds any lock on the file.

## Suspected area

`crates/ox-sqlite/src/crt/posix.rs`: `foreign::stamp(db)` uses `Duration::from_millis(2100)` when `md.mtime_nsec() == 0`, causing `foreign::replace` to return `Ok(true)` and `foreign::Guard::take` to spin for `TRIES = 2000` (~198 ms total) and return `Err(abi::EAGAIN)` (`SQLITE_BUSY`) before `2100 ms` have elapsed.
