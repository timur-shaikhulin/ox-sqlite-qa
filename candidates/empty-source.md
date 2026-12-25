**Bug hunter:** OxSmith
**Likelihood:** Feature 2 × Data 1 × Defaults 1 = 2 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `3afe2bb27bc4008eb0d6f725d878832c6963cdb8`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: reproduced with a program of its own, also with a source that is a file of zero bytes. SQLite's documentation of `sqlite3_backup_step` names both refusals, and the original compares the page sizes before it looks at the number of pages. A source with at least one page, and a destination that is an ordinary file without a write-ahead log, are treated alike. The agent added the third case.

A backup from a database that has no page yet, but has a page size set by `PRAGMA page_size`, takes that size to be 4096. If the destination is in memory or in WAL mode, a backup that SQLite refuses is done and empties the destination without an error, and one that SQLite does is refused.

## Minimal reproduction

```rust
use rusqlite::{backup::Backup, Connection};
let source = Connection::open_in_memory()?;
source.execute_batch("PRAGMA page_size=1024")?;
let mut copy = Connection::open_in_memory()?;
copy.execute_batch("CREATE TABLE t0(a, b); INSERT INTO t0 VALUES(1, 'one')")?;
println!("{:?}", Backup::new(&source, &mut copy)?.step(-1)); // then: is t0 still there?
```

`empty_to_wal`: the same with a destination that is a file in WAL mode. `empty_to_same`: both databases with `PRAGMA page_size=8192`.

Kept as `checks/6-database-copies/repro/empty-source-loses-page-size.sh`

## Expected (original SQLite)

```
empty_to_memory  Err("attempt to write a readonly database"), the destination: page_size=Ok(Integer(4096)) page_count=Ok(Integer(2)) … t0=Ok("1:1:3:c11cdd01f6f068ab")
empty_to_wal     Err("attempt to write a readonly database"), the destination: page_size=Ok(Integer(4096)) page_count=Ok(Integer(2)) … t0=Ok("1:1:3:c11cdd01f6f068ab")
empty_to_same    Ok(Done), the destination: page_size=Ok(Integer(8192)) page_count=Ok(Integer(1)) …
```

## Actual (ox-sqlite)

```
empty_to_memory  Ok(Done), the destination: page_size=Ok(Integer(4096)) page_count=Ok(Integer(1)) …
empty_to_wal     Ok(Done), the destination: page_size=Ok(Integer(4096)) page_count=Ok(Integer(1)) …
empty_to_same    Err("attempt to write a readonly database"), the destination: page_size=Ok(Integer(8192)) page_count=Ok(Integer(2)) … t0=Ok("1:1:3:c11cdd01f6f068ab")
```

(`…`: the same on both sides. No `t0=` at the end: the table is gone.)

## Why a user would hit this

A program that sets a page size of its own and copies a database into which nothing was written yet. Rare, but in the first two cases the destination's data is lost where SQLite keeps it.

## Suspected area

The backup module of `ox-rusqlite`: the image it makes of a source without pages is empty, and an empty image has the default page size.
