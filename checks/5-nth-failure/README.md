# The Nth allocation, read, write, sync and truncate fails

A program writes to a database. While it does, one thing fails: the Nth memory allocation, or the Nth read, write, sync or truncate of a file. This is done for **each** N, from 1 until the program gets to its end without reaching N. After each run SQLite in C judges the file.

The same is done with SQLite in C as the engine, so a finding is a difference, not SQLite's own behaviour.

It runs every night and by hand, not on pushes (`NIGHTLY`). No N is left out and nothing is sampled. The N are divided over the runners (`SHARDS`, `plan.txt`) and over the cores of each.

## What fails

| Fault | What the engine sees |
|---|---|
| `alloc` | the allocation gives no memory |
| `read` | the read gives EIO |
| `write` | nothing is written, EIO |
| `full` | half of the bytes are written, then ENOSPC |
| `sync` | `fsync` or `fdatasync` gives EIO |
| `truncate` | `ftruncate` gives EIO |

Each in two ways. `once`: only the Nth fails, and the program tries the transaction again. `stays`: the Nth fails and every later one too, also in the rollback and when the connection is closed.

**The layer of the file faults** (`probe/shim.c`): the functions of the C library (`read`, `pread`, `write`, `pwrite`, `fsync`, `fdatasync`, `ftruncate`, ...). The probe has its own, and SQLite in C and Rust's standard library, so ox-sqlite, both call them. ox-sqlite is not changed for this. Only files in the folder of the database count: the database, its journal, the log, the `-shm` file, temporary files, and the folder itself when it is synced.

**The layer of the memory faults**: the `malloc` and `realloc` below `sqlite3MemMalloc` and `sqlite3MemRealloc`. In C this is `SQLITE_CONFIG_MALLOC`. ox-sqlite has no public way to change its allocator from Rust, so `patch_ox.sh` changes these two calls in a scratch copy of its source, and nothing else of the engine. So both engines fail at the same place, and the Nth allocation is the same one in both.

No small allocation is hidden from this. SQLite can serve small allocations from a pool of the connection ("lookaside"), which would not get to `malloc`. Both engines are built with `SQLITE_OMIT_LOOKASIDE` (`ci/sqlite-flags.txt`), so there is no such pool. The check still turns it off with `SQLITE_CONFIG_LOOKASIDE` before it starts an engine, and prints `LOOKASIDE` lines: the connection's counters, which are 0, and the number of allocations with and without this call, which is the same.

## The program

`probe/src/scenarios.rs`. Each transaction adds 1 to a counter in the file, so the state of a file is a number. Two or three transactions are done in a run. The page size is 1024 and the cache is mostly 8 pages, so pages are also written before the commit.

| Scenario | Journal mode | What |
|---|---|---|
| `txn` | DELETE, WAL | insert, update and delete in one transaction; all in the cache until the commit |
| `spill` | DELETE, TRUNCATE, PERSIST, WAL | the same with a cache of 8 pages |
| `auto` | DELETE, WAL | one statement without BEGIN, with a trigger |
| `stmt` | DELETE, WAL | a statement that fails half way, savepoints, `ROLLBACK TO` |
| `rollback` | DELETE, TRUNCATE, PERSIST, WAL | between two transactions, one that makes the file longer than the cache holds and then does `ROLLBACK` |
| `ddl` | DELETE, WAL | create, alter, rename and drop tables and an index |
| `vacuum` | DELETE, WAL | `VACUUM` between two transactions |
| `autovac` | DELETE, WAL | `auto_vacuum=FULL`: the file gets shorter |
| `fts` | DELETE, WAL | FTS5 and R-Tree |
| `attach` | DELETE | one transaction over two files |
| `recover` | DELETE, WAL | the database was left by a killed program, which had made the file longer, so the recovery meets the fault too |
| `takeover` | DELETE, WAL | the same, and the killed program used SQLite in C |
| `ckpt` | WAL | small automatic checkpoints, `wal_checkpoint(TRUNCATE)` and `(RESTART)` |
| `mode` | DELETE to WAL and back | `journal_mode` is changed between transactions |
| `excl` | DELETE, WAL | `locking_mode=EXCLUSIVE` |
| `unixvfs` | DELETE, WAL | `vfs=unix` in place of ox-sqlite's default |

**Truncate.** In DELETE mode a file gets shorter when a rollback or a recovery takes back what made it longer (`rollback`, `recover`, `takeover`), and in `vacuum`, `autovac` and `mode`. In the other scenarios nothing is made shorter, in SQLite in C as well: `txn`, `spill`, `auto`, `stmt`, `ddl`, `fts`, `attach`, `excl` and `unixvfs` with DELETE, and `spill` with PERSIST. The check prints `ZERO (allowed)` for each of these. A scenario that is not in this list (`NO_TRUNCATE`) fails when it makes no truncate.

## When it fails

The shard fails (exit 1) when one of these happens, with either engine. A problem of a single run is tried twice more, and the line says how often it came again. The comparisons of a whole row (the last four in this list) are not tried again.

- `DAMAGED`: `integrity_check` is not ok, or the file cannot be read.
- `MIXED`, `HALF`: the content is neither the state before nor after a transaction, or only one of two attached files has it. The whole content is compared, not only the counter.
- `LOST`: a commit was reported as done and is not in the file.
- `UNCOMMITTED`: a transaction is in the file that never got to its commit. (If the commit itself gave an error, both states are right, as in SQLite.)
- `CHANGED`: ox-sqlite reads one state, and SQLite in C another after ox-sqlite closed the file.
- `TWO STATES`: the two ways of judging a file (below) end in different states.
- `LIVE`, `LIVE-MIXED`: the program itself reads something wrong after the fault. With `stays` it reads only the counter, and an attached file is not read by the program itself. Both are in what is judged afterwards.
- `PANIC`, `CRASH`, `HANG` (90 s).
- `HARNESS`: the check itself did not do what it should: an N that was not reached, a fault that never happened, a scenario that does not exist, calls in C and none in ox-sqlite.
- After a failed allocation, an N where ox-sqlite gives other result codes than C, keeps another amount of memory, or has the transaction of the failed commit in the file where C has not (or the other way round).
- `FEWER ERRORS`: of the writes, syncs and truncates that fail once, fewer gave the program an error in ox-sqlite than in C.
- `SILENT READS`: of the reads that fail once, more gave no error in ox-sqlite than in C, without the known ones below.
- `NEW COURSE`: after a failed call on a file, a row of result codes (a "course") that C gives for no N. Here the N are not compared one by one: ox-sqlite makes a few calls more. Each N with such a course is looked at, and only these are known and allowed:
  - `pread db 4@24` and `pread aux.db 4@24`: ox-sqlite reads the change counter of the database file once more. When this read fails, no result code and no data changes.
  - `pread ... 1@0` of a journal (`db-journal`, a file in the folder `db-journal/`, or in ox-sqlite's `db-ox-jrn0/`): it looks if the journal is hot. When this fails, no result code and no data changes, but the folder can stay (below).
  - `pwrite db-shm 128@0`: ox-sqlite writes what C has in shared memory. The error is C's `SQLITE_IOERR_SHMMAP` (5386).

A file that ox-sqlite wrote is judged on two ways. On one, ox-sqlite opens it again, reads all and closes it, and then C judges it. On the other, C judges it as the program left it; if the journal's folder is still there, the three commands of ox-sqlite's `docs/limitations.md` are done before, word for word.

Also printed, without failing:

- For each scenario and fault, which files the failed calls were on, as the number of N in C and in ox-sqlite. Temporary files are one name, `tmp/*`.
- Which calls failed once and no statement gave an error, for example the sync of a folder after a journal was made, which both ignore.
- The known courses that C does not have, all of them; for allocations that differ, up to five N per row; and each call on the files for the first problems. These traces are only for ox-sqlite.
- `FOLDER STAYS`: one call failed, and the journal's folder is still there after the connection was closed (up to five per row).
- What another program with SQLite in C says while that folder is there.

**The folder that stays.** In ox-sqlite a journal is a folder, `db-journal/`. The column `folder_left` counts the runs after which it is still there. It is always 0 for C, whose journal is a file, so this is no comparison. With `stays` the usual cause is a rollback that could not be done, and C leaves a hot journal then. This is not the only cause. There is one known case where all statements and the close return 0: with TRUNCATE and PERSIST, when the last 1-byte read of the journal fails once (`crt/posix.rs`, lines 578 to 581: a read that fails counts as a hot journal). It comes with `spill` and `rollback`. The data is right. But until the three commands of `docs/limitations.md` are run, another program with SQLite in C can open the file and then neither read nor write it: `disk I/O error` (`SQLITE_IOERR_READ`, 266) for both. Measured in this check for each N of `once` and every 50th N of `stays`. For a few N of `stays` it is `unable to open database file` (14) instead.

The shard `self-test` plants faults and fails if one is not seen:

- around the engines: a commit that says ok and did nothing, a part of a transaction left out, a transaction committed before its error, a panic, an abort, overwritten bytes, a wrong number of free pages (`integrity_check` tells it in several rows), an old attached file, a deleted journal of a killed program, a failed COMMIT that says ok, and writes that are left out and reported as done;
- through a whole sweep, which has to end with exit 1 and a line `PROBLEM`: a failed COMMIT that says ok, and the wrong number of free pages;
- in the source of ox-sqlite, in a scratch copy (`patch_ox.sh`), also through a whole sweep: a rollback that does not write back each fifth page (found as `DAMAGED`), and the error of the journal's sync dropped (found as `FEWER ERRORS`).

It also checks that `plan.txt` has each scenario in each journal mode once for the files and once for the memory.

## Results

ox-sqlite 0.2.1 (`4f329ef`), SQLite 3.55.0, run 53180222621: no damaged file, no lost commit, no wrong data and no panic. The longest shard took 9 minutes.

The fault really happened in 322,418 runs of SQLite in C and 322,674 runs of ox-sqlite. For `once`, and the same again for `stays`:

| Fault | SQLite in C | ox-sqlite |
|---|---:|---:|
| `alloc` | 59,735 | 59,735 |
| `read` | 31,100 | 31,170 |
| `write` | 34,162 | 34,177 |
| `full` | 34,162 | 34,177 |
| `sync` | 2,004 | 2,032 |
| `truncate` | 46 | 46 |

## What is not covered

- Calls that fail other than these: open, delete, rename, locks, `stat`, directories (`mkdir`, `rmdir`), `mmap`.
- The `-shm` file after it was made: C reads and writes it in shared memory, ox-sqlite's default in its own memory. `PRAGMA mmap_size` is not used.
- Memory outside of the engine's allocator: what ox-sqlite's Rust functions allocate for parameters and results (`checks/6-variant-hunt/oom`), and the growth of its whole memory.
- Two faults at different places in one run, other than `stays`.
- The `N` of calls on files are not compared one by one with C (see `NEW COURSE`).
- A power loss after a failed sync: the files are on a RAM disk, so what was written is there. A sync that fails is seen only by what the engine does next.
- A second connection that reads or writes at the same time. Prepared statements that are kept and used again, bound parameters, incremental blobs and the backup API.
- `journal_mode=MEMORY` and `OFF`: SQLite says that a failure may damage the file. `attach` in WAL mode: SQLite does not promise one commit for both files.
- Windows, macOS, and ox-rusqlite.

## One N again

In a CI job, after the shard has built the probe: `nth one FOLDER ox spill delete write once 17` runs one N and prints every call on the files. The shard does this itself for the first problems it finds.
