**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 1 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Probe mistake (both sides get the same damaged file and the same SELECT error; backup_malformed_schema_opened_before is not among the DIFF rows, so SAME), behaviour SQLite does not define (sqlite3_backup_step copies pages without parsing the source's schema, and CI shows a full copy), explanation against the source (Backup::look prepares SELECT EXISTS on sqlite_schema through row_of and returns its error), documented limits, duplicates #38/#94/#99, quotes against rusqlite.tsv.

## Minimal reproduction

The schema of a database has a broken `CREATE TABLE` text, so its tables cannot be read. SQLite's backup copies pages and does not look at the schema, so it still makes a full copy of the file. ox-rusqlite's backup fails and copies nothing.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
use rusqlite::{backup::Backup, Connection, Result};
use std::time::Duration;

fn main() -> Result<()> {
    let c = Connection::open("a.db")?;
    c.execute_batch(
        "CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t VALUES(1,'a');
         PRAGMA writable_schema=ON;
         UPDATE sqlite_schema SET sql='CREATE TABLE broken(' WHERE name='t'",
    )?;
    drop(c);

    let from = Connection::open("a.db")?;
    let mut to = Connection::open("b.db")?;
    let b = Backup::new(&from, &mut to)?;
    println!("{:?}", b.run_to_completion(5, Duration::ZERO, None));
    Ok(())
}
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe, whose database has more pages.

Kept as `checks/6-variant-hunt-4/repro/backup-malformed-schema.sh`; it runs the case `backup_malformed_schema` of the check's probe.

## Expected (original SQLite)

The line is the case and its value: a `SELECT` on the source, the result of the backup (`()` is success), a `SELECT` on the copy, the lengths of the two files, bytes 18 and 19 of the copy, and the number of bytes that differ outside the header's counters.

```
backup_malformed_schema	read=err(DatabaseCorrupt,11) () copy=err(DatabaseCorrupt,11) lengths=53248,53248 format=Some([1, 1]) differ=1
```

## Actual (ox-sqlite)

```
backup_malformed_schema	read=err(DatabaseCorrupt,11) err(DatabaseCorrupt,11) copy=err(Unknown,1) lengths=53248,0 format=None differ=0
```

The backup fails with `DatabaseCorrupt`, and the destination file stays empty (0 bytes).

When the source connection had read the schema before it was damaged (`backup_malformed_schema_opened_before`), both sides give the same result.

## Why a user would hit this

A database is damaged, and the program makes a copy of it with the backup API before it tries a repair, or a nightly backup runs on it. With SQLite there is a copy to work on. Here there is none.

## Suspected area

By the code, not run: `Backup::look` in `crates/ox-rusqlite/src/lib.rs`. To keep the source read during a step, it prepares and runs `SELECT EXISTS (SELECT 1 FROM "main".sqlite_schema)` on the source connection. Preparing it reads and parses the whole schema, which fails here, and the step returns that error. rusqlite's `Backup::step` is one call of `sqlite3_backup_step`, which runs no SQL.

Related, but not the same: #94 (closed) was about the backup's own SQL being seen by the program's trace and authorizer. Those callbacks are not used here.
