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

## The program

`probe/src/scenarios.rs`. Each transaction adds 1 to a counter in the file, so the state of a file is a number. Two or three transactions are done in a run. The page size is 1024 and the cache is mostly 8 pages, so pages are also written before the commit.

| Scenario | Journal mode | What |
|---|---|---|
| `txn` | DELETE, WAL | insert, update and delete in one transaction; all in the cache until the commit |
| `spill` | DELETE, TRUNCATE, PERSIST, WAL | the same with a cache of 8 pages |
| `auto` | DELETE, WAL | one statement without BEGIN, with a trigger |
| `stmt` | DELETE, WAL | a statement that fails half way, savepoints, `ROLLBACK TO` |
| `ddl` | DELETE, WAL | create, alter, rename and drop tables and an index |
| `vacuum` | DELETE, WAL | `VACUUM` between two transactions |
| `autovac` | DELETE, WAL | `auto_vacuum=FULL`: the file gets shorter |
| `fts` | DELETE, WAL | FTS5 and R-Tree |
| `attach` | DELETE | one transaction over two files |
| `recover` | DELETE, WAL | the database was left by a killed program, so the recovery meets the fault too |
| `takeover` | DELETE, WAL | the same, and the killed program used SQLite in C |
| `ckpt` | WAL | small automatic checkpoints, `wal_checkpoint(TRUNCATE)` and `(RESTART)` |
| `mode` | DELETE to WAL and back | `journal_mode` is changed between transactions |
| `excl` | DELETE, WAL | `locking_mode=EXCLUSIVE` |
| `unixvfs` | DELETE, WAL | `vfs=unix` in place of ox-sqlite's default |

## When it fails

The shard fails (exit 1) when one of these happens, with either engine. Each is tried twice more, and the line says how often it came again.

- `DAMAGED`: `integrity_check` is not ok, or the file cannot be read.
- `MIXED`, `HALF`: the content is neither the state before nor after a transaction, or only one of two attached files has it. The whole content is compared, not only the counter.
- `LOST`: a commit was reported as done and is not in the file.
- `UNCOMMITTED`: a transaction is in the file that never got to its commit. (If the commit itself gave an error, both states are right, as in SQLite.)
- `LIVE`, `LIVE-MIXED`: the program itself reads something wrong after the fault.
- `PANIC`, `CRASH`, `HANG` (90 s).
- `HARNESS`: the check itself did not do what it should, for example an N that was not reached.
- After a failed allocation, an N where ox-sqlite gives other result codes than C, or keeps another amount of memory.
- After a failed call on a file, a row of result codes (a "course") that C gives for no N. Here the N are not compared one by one: ox-sqlite makes a few calls more. Two kinds are known and only printed: an extra read whose failure changes nothing, and the write of 128 bytes to the `-shm` file, for which C uses shared memory (the error is the same `SQLITE_IOERR_SHMMAP`).

A file that ox-sqlite wrote is judged on two ways. On one, ox-sqlite opens it again, reads all and closes it, and then C judges it. On the other, C judges it as the program left it; if the journal's folder is still there, the three commands of ox-sqlite's `docs/limitations.md` are done before, word for word.

Also printed, without failing: which calls failed once and no statement gave an error, with the number in C and in ox-sqlite (for example the sync of a folder after a journal was made, which both ignore); and each N where one call failed and the journal's folder is still there after the connection was closed (`FOLDER STAYS`). The column `folder_left` of the table counts these for `stays` too: a rollback that cannot be done leaves a hot journal, in C as well.

The shard `self-test` plants faults and fails if one is not seen: a commit that says ok and did nothing, a part of a transaction left out, a transaction committed before its error, a panic, an abort, overwritten bytes, an old attached file, a deleted journal of a killed program, a failed COMMIT that says ok, and writes that are left out and reported as done.

## What is not covered

- Calls that fail other than these: open, delete, rename, locks, `stat`, directories (`mkdir`, `rmdir`), `mmap`.
- The `-shm` file after it was made: C reads and writes it in shared memory, ox-sqlite's default in its own memory. `PRAGMA mmap_size` is not used.
- Memory outside of the engine's allocator: what ox-sqlite's Rust functions allocate for parameters and results (`checks/6-variant-hunt/oom`), and the growth of its whole memory.
- Two faults at different places in one run, other than `stays`.
- A power loss after a failed sync: the files are on a RAM disk, so what was written is there. A sync that fails is seen only by what the engine does next.
- A second connection that reads or writes at the same time. Prepared statements that are kept and used again, bound parameters, incremental blobs and the backup API.
- `journal_mode=MEMORY` and `OFF`: SQLite says that a failure may damage the file. `attach` in WAL mode: SQLite does not promise one commit for both files.
- Windows, macOS, and ox-rusqlite.

## One N again

In a CI job, after the shard has built the probe: `nth one FOLDER ox spill delete write once 17` runs one N and prints every call on the files. The shard does this itself for the first problems it finds.
