**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 3 × Defaults 2 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23; not in 0.2.22)
**Found by check:** 8 real projects (looking at what imessage-exporter's read-only connections meet since 0.2.23)
**Refuted by a fresh agent:** attempted and failed (checked every number against both raw logs, the harness, and the path through `posix.rs`; searched the docs and the issues); it corrected the text on writes and on connections beside a writer

## Minimal reproduction

Linux, a database in the default journal mode, 50,000 look-ups by primary key without `BEGIN`, by three kinds of connection. Built with `--release`.

```rust
use rusqlite::{Connection, OpenFlags};
use std::time::Instant;

fn read(what: &str, db: &Connection) {
    let mut s = db.prepare("SELECT length(a) FROM t WHERE id=?1").unwrap();
    let t = Instant::now();
    for i in 0..50_000i64 {
        s.query_row([i % 10_000 + 1], |r| r.get::<_, i64>(0)).unwrap();
    }
    println!("{what}: {:?}", t.elapsed());
}

fn main() {
    let db = Connection::open("app.db").unwrap();
    db.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT);
        WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<10000)
        INSERT INTO t SELECT x, 'row '||x FROM n").unwrap();
    read("ordinary connection", &db);
    drop(db);
    read("read-only connection", &Connection::open_with_flags("app.db", OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap());
    read("VFS unix", &Connection::open_with_flags_and_vfs("app.db", OpenFlags::default(), "unix").unwrap());
}
```

`rusqlite` is rusqlite 0.43.0 over SQLite 3.55.0 for the expected output, and `ox-rusqlite` under the same name for the actual one.

Kept as `checks/8-real-projects/repro/small-reads.sh`, whose output is below: it takes the best of three and prints whether the two last ones take less than 5 times as long as the first. (`drop(db)` is needed: while an ordinary connection of the same process has the file, the cost is not there.)

## Expected (original SQLite)

```
read-only connection: 50000 reads take less than 5 times as long as by an ordinary one: true
connection with the VFS unix: 50000 reads take less than 5 times as long as by an ordinary one: true
```

## Actual (ox-sqlite)

```
read-only connection: 50000 reads take less than 5 times as long as by an ordinary one: false
connection with the VFS unix: 50000 reads take less than 5 times as long as by an ordinary one: false
```

The times of run 51677451055 (GitHub's `ubuntu-24.04`, best of three; a second measurement of each was within 2 %):

| 50,000 reads by | original | ox-sqlite main | main with `byte_range_locks` | 0.2.22 |
|---|---|---|---|---|
| an ordinary connection | 139 ms | 144 ms | 134 ms | 135 ms |
| a connection opened read-only | 143 ms | **2126 ms** (15x) | 202 ms | 203 ms |
| a connection with the VFS `unix` | 139 ms | **2062 ms** (15x) | 203 ms | 201 ms |

In the same run, 3000 single `UPDATE`s by a connection with the VFS `unix` and `synchronous=OFF` took 78 ms with the original, 789 and 1045 ms with ox-sqlite main (10 to 13x), and 97 and 104 ms with 0.2.22.

For reads it is a cost for each transaction, about 40 µs here (70 µs on the runner of an earlier run, 51676594192: 3.8 s instead of 0.27 s), for the `UPDATE`s 240 to 320 µs. With all reads in one `BEGIN` … `COMMIT` it is gone (run 51676594192: 27 to 31 ms, the original 9 ms). WAL mode was not measured.

## Why a user would hit this

A program that only looks things up opens its database read-only: a cache, a dictionary, a file that comes with the program. Without `BEGIN`, each query is a transaction. README.md and docs/ox-rusqlite.md name both, opening read-only and the VFS `unix`, as the ways to share a file that is not in WAL mode between processes.

docs/ox-rusqlite.md says that such a connection has the link "only while it reads or writes", but not that this costs anything. The feature `byte_range_locks` avoids it, at the price of a crate with `unsafe` code.

## Suspected area

`foreign` and `State::guard`, `State::let_in` in `crates/ox-sqlite/src/crt/posix.rs`: for each such transaction the link in the place of the journal is made and removed, `/proc/self/fd` is read for the file's name and `/proc/locks` for other programs' locks. A transaction that writes also syncs the folder (`foreign::sync`), even with `synchronous=OFF`. Which of these costs most was not measured.
