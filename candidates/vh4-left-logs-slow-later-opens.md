**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 2 = 4 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Checked for noise (each engine is compared with itself, medians of 300, margin 3x + 0.1 ms, 2 runs agree), for a growing directory (same for both engines), and for another growing list (instances() drops dead entries at each open, all() removes unused files). Log::open does go through the whole logs() list with a stat per entry under a global lock. Checked #28, #37 and the README speed limit: a fixed cost or factor, not growth. The artifact with times.txt is blocked here too.

## Minimal reproduction

One process opens 5000 WAL databases one after the other, each with a log that a crash left, reads each with a read-only connection and closes it. A read-only connection cannot copy the log into the database, so the log stays. In SQLite the last ones are not over 3 times slower than the first. In ox-sqlite they are.

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe. `rusqlite` is rusqlite 0.44 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. The original opens files with the VFS `unix`, as rusqlite's own build does; ox-rusqlite uses its default.

```rust
// 0.db .. 4999.db: copies of one small WAL database, each with its -wal file
let mut times = Vec::new();
for i in 0..5000 {
    let start = Instant::now();
    let c = Connection::open_with_flags(format!("{i}.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
    drop(c);
    times.push(start.elapsed());
    std::fs::remove_file(format!("{i}.db-shm"))?; // only to save space, not timed
}
// compare the median of times[20..320] with that of times[4700..]
```

Kept as `checks/6-variant-hunt-4/repro/left-logs-slow-later-opens.sh`; it runs the case `time_open_after_many_left_logs` of the check's probe.

## Expected (original SQLite)

```
time_open_after_many_left_logs	over 3x slower at the end: false
```

## Actual (ox-sqlite)

```
time_open_after_many_left_logs	over 3x slower at the end: true
```

"over 3x slower" means: the median of the last 300 is more than 3 times the median of 300 near the start, plus 0.1 ms. Each engine is compared with itself, so its general speed does not matter. Both runs of each engine gave the same answer. All rows were read correctly on both sides.

## Why a user would hit this

A tool goes through a large directory of WAL databases that were copied with their logs (backups, or the data of many devices or users) and reads each one read-only in one process. With a few hundred databases it is hardly noticed. A connection that may write normally removes the log when it closes, so it does not add to this.

## Suspected area

By the code: `Log::open` in `crates/ox-sqlite/src/crt/posix.rs`. The process keeps a list of the logs that were left when they were closed (`logs()`), and an entry of another database stays there. Each time the log of a database is opened that is not open already, the whole list is gone through, and the system is asked about the file of each entry (`names.id`). So the time of one open grows with the number of logs left before, and the time of all of them with its square. The list is there to refuse a second name of a database (a hard link, a rename) while its log is left behind.

The documented limit on speed is about the engine being slower by a steady factor. Here the time grows with what the process did before.

No earlier issue is about this. #28 brought the list; #37 (opening a connection is slower, accepted) is a fixed cost for each open.
