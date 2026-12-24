**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 1 = 3, raised because a `SELECT` gives a wrong result on ordinary data (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Nondeterminism: each case ran twice on each engine, in one thread, none was unstable. Quotes: all six lines match the CI output. Probe: `sqlite3_config` is called before the first connection and returns 0 on both engines. Documentation: `sqlite3.h` asks only for a single thread and sets no limit on connections; no document of ox-sqlite names a limit for this mode. Duplicates: no issue mentions it.

## Minimal reproduction

Needs `SQLITE_CONFIG_SINGLETHREAD` and two `Library` values that use one WAL file. Everything runs in one thread. ox-rusqlite never sets this mode itself.

1. Make two `Library` values. Call `sqlite3_config(SQLITE_CONFIG_SINGLETHREAD)` on each before its first connection.
2. Library 1 opens connection `a`: `PRAGMA journal_mode=WAL; CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t(x) VALUES('a')`.
3. Library 2 opens connections `b` and `c` on the same file. Both run `SELECT count(*) FROM t`: 1.
4. `b`: `BEGIN; SELECT count(*) FROM t`, and stays in that read transaction.
5. `a`: `INSERT INTO t(x) VALUES('n')` returns 0 (committed).
6. `c`, which is in no transaction: `SELECT count(*) FROM t`. SQLite gives 2, ox-sqlite gives 1.

The original has one library per process, so there `a`, `b` and `c` are connections of one single-thread library.

Kept as `checks/6-variant-hunt-4/repro/single-thread-stale-reads.sh`; it runs the cases `api_single_second_reader`, `api_single_second_writer` and `api_single_checkpoints` of the check's probe.

## Expected (original SQLite)

```
api_single_second_reader	config=0 1 1 1 0 2 0 3 0 4 1 4
api_single_second_writer	config=0 1 1 0 0 3 0 0 5 0 0 7 7 ok
api_single_checkpoints	config=0 1 0 -1/-1 -1/-1 2 2 0 5/4 5/5 3 3 0 err 5 1/1 4 4 0 err 5 1/1 5 5 0 err 5 0/0 6
```

## Actual (ox-sqlite)

```
api_single_second_reader	config=0 1 1 1 0 1 0 1 0 1 1 4
api_single_second_writer	config=0 1 1 0 5 2 0 0 4 0 0 6 6 ok
api_single_checkpoints	config=0 1 0 -1/-1 -1/-1 2 2 0 5/4 5/5 3 3 0 err 5 6/6 4 4 0 err 5 7/7 5 5 0 err 5 0/0 6
```

How to read them:

- **`second_reader`, the stale read.** Steps 5 and 6 run three times. After each commit of `a` (`0`), `c` counts 2, 3, 4 in SQLite and 1, 1, 1 in ox-sqlite. When `b` has ended its transaction, the last count is 4 in both.
- **`second_writer`, a refused write.** In place of the `SELECT`, `c` inserts a row too. In ox-sqlite its first `INSERT` fails with 5 (`SQLITE_BUSY`), although nobody else is writing. The next two work. So the table has 6 rows at the end, not 7. The refusal is reported, so no write is lost silently, and `integrity_check` says `ok`. The probe sets no busy timeout.
- **`checkpoints`, a log that is not started again.** Here the writer is the only connection of its library. After the log was copied completely (`5/5`), SQLite starts it again at the next commit (`1/1`), ox-sqlite goes on adding to it (`6/6`, `7/7`). The row counts are right here.

What does not differ in the same run (its log prints only cases that differ, and says `75 SAME`, `15 DIFF`):

- `api_control_serialized_second_reader`: the first case with two libraries in the default threading mode.
- `api_control_single_one_library`: the first case in single-thread mode, with all connections in one `Library`.
- `api_single_no_other_reader`: two single-thread libraries, without a second connection that holds a read transaction.

## Why a user would hit this

This is about the stale `SELECT` and the refused `INSERT`. A program with one thread turns mutexes off, because it needs none, and has two `Library` values on one WAL file. While one connection keeps a read transaction open, the others of its library miss new commits, without an error.

SQLite allows this use. `SQLITE_CONFIG_SINGLETHREAD` "puts SQLite into a mode where it can only be used by a single thread"; it does not limit the number of connections. That several libraries of a process share a file is meant to work in ox-sqlite since 0.2.16 (#28). No limit for single-thread mode is documented.

## Suspected area

By the code, not run separately. Each `Library` has its own copy of the WAL index. `catch_up` in `crates/ox-sqlite/src/crt/posix.rs` brings in what others changed. It runs in `record_lock` and in `pthread_mutex_lock`.

SQLite reads the index again after `xShmBarrier`. In C, `unixShmBarrier` is a memory barrier, and takes a mutex "for redundancy". In ox-sqlite only the mutex leads to `catch_up`. In single-thread mode there is no mutex (`unixBigLock` is null), so `unixShmBarrier` does nothing. If another connection of the library already has the same read lock, `unixShmLock` makes no system call either, and the copy stays old.

In `checkpoints` the order seems to matter, by the code: `walTryBeginRead` compares `nBackfill` with `mxFrame` before it takes any lock, so it still sees the value from before the other library's checkpoint. It then takes an ordinary read mark instead of lock 0, and `walRestartLog` starts the log again only with lock 0.
