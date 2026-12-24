**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared the quoted lines with the CI output, read the probe and `deserialize_read_exact` on both sides (rusqlite 0.43.0 has the same one as 0.44.0), and searched the documents and #149 for this case. It did not run anything again. The bug stood.

## Minimal reproduction

`deserialize_read_exact` replaces a database with bytes from a reader. With a size of 0 rusqlite returns an error with code 7 and the database stays. ox-rusqlite returns `Ok`, and the database is empty. With a size that SQLite cannot allocate the error is another one.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// c is a database with one table

// deserialize_empty_reader
c.deserialize_read_exact("main", std::io::empty(), 0, false);
// SELECT count(*) FROM sqlite_schema

// deserialize_size_not_allocatable
c.deserialize_read_exact("main", std::io::empty(), 3 << 30, false);
// SELECT count(*) FROM b
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-5/repro/api-deserialize-size.sh`; it runs the cases `deserialize_empty_reader` and `deserialize_size_not_allocatable` of the check's probe.

## Expected (original SQLite)

The value is the result of the call and then the count.

```
deserialize_empty_reader	err(SqliteFailure 7) 1
deserialize_size_not_allocatable	err(SqliteFailure 7) 1
```

## Actual (ox-sqlite)

```
deserialize_empty_reader	() 0
deserialize_size_not_allocatable	err(SqliteFailure 10: failed to fill whole buffer) 1
```

In the second case the table is there on both sides. rusqlite fails before it reads (code 7), ox-rusqlite reads first and fails there (code 10). Here only the error differs, and the reader is empty anyway, so this is the weaker half.

## Why a user would hit this

A program loads its saved state from a file into the open in-memory database, with the file's length as the size. The file is empty because a crash cut off its writing. With rusqlite the load fails and what is in memory stays. With ox-rusqlite the load succeeds and the tables are gone.

## Suspected area

By the code, not run: `deserialize_read_exact` in `crates/ox-rusqlite/src/lib.rs` reads into a `Vec` of the given size. rusqlite's in `src/serialize.rs` asks `sqlite3_malloc64` for the memory first, which gives nothing for a size of 0 and for one over SQLite's limit, and returns `SQLITE_NOMEM`. So the refusal of size 0 is a side effect of the allocation and not a check of its own, but it keeps the tables.

Related, but not the same:

- #149 (closed) was the error of `serialize` with an unknown schema.
