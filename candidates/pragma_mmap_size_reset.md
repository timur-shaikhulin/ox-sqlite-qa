**Likelihood:** Feature 2 × Data 3 × Defaults 2 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `5865f0065ec3c4c8fee5077eff09d8939f6bb705`
**Found by check:** 2 upstream tests (`test/mmap3.test`, Check 2c TCL suite)
**Refuted by a fresh agent:** attempted and failed (checked determinism across repeated runs and `mmap3.test`, version/flag parity including `SQLITE_MAX_MMAP_SIZE`, ASan+UBSan `ORIG_SQLITE3_SAN` exit 0, `diff_run.sh` / `qa-shell` file-backed `test.db` behavior, and independence from open OOM issues)

## Minimal reproduction

```sql
PRAGMA mmap_size = 67108864;
CREATE TABLE t(a INT);
PRAGMA mmap_size;
```

Kept as `regressions/ISSUE_NUMBER.sql`; every CI run checks it.

## Expected (original SQLite)

```
67108864
67108864
```

## Actual (ox-sqlite)

```
67108864
0
```

## Why a user would hit this

Rust applications and connection pools (`rusqlite`, `sqlx`) commonly enable memory-mapped I/O on file-backed databases at connection setup (`PRAGMA mmap_size = 67108864;` or `268435456`). As soon as the connection writes to or maps the database file, `ox-sqlite` resets the active `mmap_size` limit to `0`, silently disabling memory-mapped I/O and returning `0` on subsequent `PRAGMA mmap_size;` queries.

## Suspected area

`src/os_unix.c` (`unixRemapfile` / `unixMapfile` / `SQLITE_FCNTL_MMAP_SIZE`) and `ox-sqlite`'s POSIX `mmap` runtime support for file-backed `MAP_SHARED` mappings: when `osMmap(..., MAP_SHARED, h, 0)` returns `MAP_FAILED`, `unixRemapfile` sets `pFd->mmapSizeMax = 0`.
