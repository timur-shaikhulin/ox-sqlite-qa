**Bug hunter:** OxSmith

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `c1ddbf070f5f29a03bb4f01d44c6d94fa1f2f756`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared every quoted time, ratio and time per call with the CI log, asked whether the times are noise (no overlap: the fastest ox-sqlite process still takes at least 3.4 times as long as the slowest original), read the probe, the build of both sides and the blob code of both crates (the same calls, both release builds), and looked for a documented limit and an older issue (#191, #219 and #235 are near, but other calls). It did not run anything again and corrected the wording. The bug stood.

The calls of an open blob (feature `blob`) take several times as long in ox-rusqlite as in rusqlite: `Blob::reopen` takes 13 times as long when the blob is open for writing and 3.5 times when it is read-only; reads and writes of 8 bytes take about 4 times as long.

## Minimal reproduction

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. This is an excerpt of the probe:

```rust
let c = Connection::open_in_memory()?;
c.execute_batch(
    "CREATE TABLE b(id INTEGER PRIMARY KEY, x BLOB);
     WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<1000) INSERT INTO b SELECT i, zeroblob(100) FROM n;
     INSERT INTO b VALUES(2000, zeroblob(1000000))",
)?;
// the last argument, read_only, is true only in time_blob_reopen_read_only
let mut blob = c.blob_open("main", "b", "x", 1, false)?;
let mut buf = [0u8; 4096];
// timed, one of them in each process:
for i in 0..2_500_000 { blob.reopen(1 + i % 1000)?; }                    // time_blob_reopen, ..._read_only
for i in 0..5_000_000 { blob.read_at(&mut buf[..8], i % 90)?; }          // time_blob_read_8
for i in 0..5_000_000 { blob.write_at(&buf[..8], i % 90)?; }             // time_blob_write_8
```

Kept as `checks/6-hooks-and-sessions/repro/blob-calls-slow.sh`; it runs these four cases.

The database is in memory, there is no `BEGIN`, and nothing is written between the calls of `reopen`. In the read case the blob is open for writing too. A database file and an open transaction were not measured.

## Expected (original SQLite)

CI prints one line for each case with the milliseconds of five processes of each engine, in turns. In full (run https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51689343343):

```
TIME time_blob_reopen: original 113 109 109 108 110 ms, ox-sqlite 1416 1447 1433 1429 1421 ms
TIME time_blob_reopen_read_only: original 109 108 109 109 111 ms, ox-sqlite 381 383 383 377 386 ms
TIME time_blob_read_8: original 93 94 96 93 90 ms, ox-sqlite 409 387 406 393 385 ms
TIME time_blob_write_8: original 111 112 111 112 112 ms, ox-sqlite 407 398 400 398 414 ms
```

## Actual (ox-sqlite)

The least of the five processes of each engine; the ratios below are of these.

```
DIFF	time_blob_reopen	108 ms	1416 ms
DIFF	time_blob_reopen_read_only	108 ms	377 ms
DIFF	time_blob_read_8	90 ms	385 ms
DIFF	time_blob_write_8	111 ms	398 ms
```

For one call: `reopen` 0.57 µs instead of 0.04 µs (13 times), read-only 0.15 µs instead of 0.04 µs (3.5 times), a read of 8 bytes 0.08 µs instead of 0.02 µs (4.3 times), a write of 8 bytes 0.08 µs instead of 0.02 µs (3.6 times).

With 4096 bytes for each read, of another row with a blob of 1 MB (2,000,000 reads), it is 250 ms and 755 ms, 3.0 times, just over the check's limit of 3. Because it is so close, that case is not part of this issue.

The README says that the safety costs speed, but gives no such number for these calls.

## Why a user would hit this

`Blob::reopen` is there to go through many rows without the cost of opening a blob for each. A program that updates a fixed-size record or a counter in the blob of each row, or reads small headers out of many blobs, makes two or three of these calls for each row. It is noticed only with about a million calls: those cost about 0.5 s more for `reopen` of a blob open for writing, 0.1 s for a read-only one, and 0.06 s for a small read or write. A program that copies large blobs in large pieces does not notice it.

## Suspected area

By the code, not measured separately:

- `Blob::reopen` of a blob open for writing first asks whether the end of its write may have to wait for a lock, and for that goes through all databases of the connection. A read-only blob skips this, and rusqlite only calls `sqlite3_blob_reopen`.
- `sqlite3_blob_read` and `sqlite3_blob_write` of the `ox-sqlite` crate copy the bytes through a buffer that is allocated and freed for each call.

Related, but not the same: #191, #219, #235.
