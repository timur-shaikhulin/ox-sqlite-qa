**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 2 = 6 (`likelihood:low`). Defaults 2: all settings are the default ones, but two `Library` values on one file are not the usual setup.
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Nondeterminism: each case ran twice on each engine, none was unstable. Probe: the value is set to 7 first and read back as 0 or 1 with result 0, so it was really written; the original uses the VFS `unix` with a real `-shm` file. Quotes: both lines match the CI output, the sentence of the documentation is exact. Documentation of ox-sqlite: nothing about this opcode. Duplicates: none.

## Minimal reproduction

Default settings, one process, one thread, two `Library` values.

1. Library 1 opens connection `a` on a new file: `PRAGMA journal_mode=WAL; CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t(x) VALUES('a')`.
2. Library 2 opens connection `b` on the same file: `BEGIN; SELECT count(*) FROM t`.
3. `a`: `sqlite3_file_control(a, "main", SQLITE_FCNTL_EXTERNAL_READER, &v)`. SQLite sets `v` to 0, ox-sqlite sets it to 1. No other process uses the file.

In the original, `a` and `b` are connections of its one library.

Kept as `checks/6-variant-hunt-4/repro/external-reader-counts-own-process.sh`; it runs the case `api_external_reader` of the check's probe.

## Expected (original SQLite)

Each pair is the result code and the value. In order: `a` before the read transaction, the count that `b` reads, `a` and then `b` during the transaction, `a` after it.

```
api_external_reader	(0, 0) 1 (0, 0) (0, 0) (0, 0)
```

## Actual (ox-sqlite)

```
api_external_reader	(0, 0) 1 (0, 1) (0, 0) (0, 0)
```

With both connections in one `Library` there is no difference: `api_control_external_reader_one_library` is not among the cases that differ in the same run.

## Why a user would hit this

A program asks with this opcode whether another process is reading the database, for example before a checkpoint, and is told yes because of its own reader. It is rare: the opcode is marked experimental, and the program needs two `Library` values on one file. No data or query result is affected.

SQLite's documentation is clear on this case: "This opcode cannot be used to detect transactions opened by clients within the current process, only within other processes."

## Suspected area

By the code, not run separately: `shared::Use::test` in `crates/ox-sqlite/src/crt/posix.rs`, the answer to `F_GETLK`. It first looks at the locks of the other instances of this process and reports them like locks of another process. In C, `unixFcntlExternalReader` (`os_unix.c`) asks the system with `F_GETLK`, which does not report the process's own locks.
