**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 2 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Compared the three rows with files.tsv (exact match). Checked ulimit in part.sh (256, and 64 for run_out). Looked for a leak: descriptors_leaked is not among the DIFF rows, and 14 DIFF + 65 SAME = 79 = all listed cases, so it ran and was SAME. Checked begin_use, lock_file (File::try_clone) and Shared::_db: 2 instead of 1, and 6 instead of 3 in WAL mode. Searched the README, #108 and issue/comment texts for descriptors: no documented limit and no duplicate.

## Minimal reproduction

A process opens many small databases, writes a row to each and keeps them open. With a limit of 256 descriptors (`ulimit -n 256`), SQLite opens all 150. ox-sqlite fails after 125. In WAL mode SQLite opens all 70, ox-sqlite fails after 41.

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe. `rusqlite` is rusqlite 0.44 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. The original opens files with the VFS `unix`, as rusqlite's own build does; ox-rusqlite uses its default.

```rust
// ulimit -n 256
let mut all = Vec::new();
for i in 0..150 {                       // WAL: 0..70
    let c = Connection::open(format!("{i}.db"))?;
    // WAL: PRAGMA journal_mode=WAL
    c.execute_batch("PRAGMA synchronous=OFF; CREATE TABLE t(x); INSERT INTO t VALUES (1)")?;
    all.push(c);
}
```

The third case, `descriptors_run_out_open`, opens one database (rollback journal) with only 0, 1, 2 or 3 descriptors left, and runs `SELECT count(*) FROM t` and `INSERT INTO t VALUES (9)`.

Kept as `checks/6-variant-hunt-4/repro/two-descriptors-per-database.sh`; it runs the cases `descriptors_150_databases`, `descriptors_70_wal_databases` and `descriptors_run_out_open` of the check's probe.

## Expected (original SQLite)

The value of the original in each CI row (case, value). In the last one, `N:` is the number of free descriptors, then the result of the `SELECT` and of the `INSERT`.

```
descriptors_150_databases	150 worked
descriptors_70_wal_databases	70 worked
descriptors_run_out_open	0:open:err(CannotOpen,14) 1:2,err(CannotOpen,14) 2:2,ok1 3:3,ok1 after:4,ok1
```

## Actual (ox-sqlite)

```
descriptors_150_databases	125 worked, then err(SystemIoFailure,3850)
descriptors_70_wal_databases	41 worked, then err(SystemIoFailure,3850)
descriptors_run_out_open	0:open:err(CannotOpen,14) 1:err(SystemIoFailure,3850),err(SystemIoFailure,3850) 2:2,err(CannotOpen,14) 3:2,ok1 after:3,ok1
```

3850 is `SQLITE_IOERR_LOCK` ("disk I/O error"), which does not tell the user that descriptors ran out. With one descriptor left SQLite can still read; ox-sqlite cannot. With two, SQLite can write; ox-sqlite needs three.

It is not a leak: the case `descriptors_leaked`, which counts the descriptors after opening and closing 20 times, is the same on both sides.

## Why a user would hit this

A server with one database per user or tenant keeps many of them open. Most Linux systems allow 1024 descriptors by default; by the numbers above that would be reached at about 500 databases, or about 170 in WAL mode, where SQLite would have room for about 1000 and 340 (calculated, not run). The usual default on macOS is 256, as in the test, but the test ran on Linux. A program with a few databases does not meet it.

The documented limits speak of memory and address space for each open database, not of descriptors.

## Suspected area

By the code: `crates/ox-sqlite/src/crt/posix.rs`. `begin_use` gives the shared state of each file a descriptor of its own to lock the file by (`lock_file`, a `File::try_clone`), beside the one SQLite has opened. For a WAL index there is one more, of the database (`Shared::_db`). That makes 2 descriptors instead of 1 for a database, and 6 instead of 3 in WAL mode, which fits the numbers above if about 5 descriptors were in use at the start (the probe did not count them). When the copy cannot be made, the lock fails, and SQLite reports that as `SQLITE_IOERR_LOCK`.

Related, but not the same: #41 (address space of each open database), and #82 (error 3850 too, but for a file that was read-only when it was first opened).
