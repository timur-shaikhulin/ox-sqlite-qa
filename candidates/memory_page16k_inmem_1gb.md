**Likelihood:** Feature 2 × Data 1 × Defaults 1 = 2 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `a927c4b21b1f2b92fc692934d6a8f3ed6bfd80f8`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: the documented 4 GiB limit (three quarters of it is rounding here), duplicates of #26 and #39
**Bug hunter:** OxHunter

## Minimal reproduction

```sql
ATTACH ':memory:' AS m;
PRAGMA m.page_size=16384;
CREATE TABLE m.t(id INTEGER PRIMARY KEY, x BLOB);
INSERT INTO m.t VALUES(1, zeroblob(100000000));
INSERT INTO m.t VALUES(2, zeroblob(100000000));
INSERT INTO m.t VALUES(3, zeroblob(100000000));
INSERT INTO m.t VALUES(4, zeroblob(100000000));
INSERT INTO m.t VALUES(5, zeroblob(100000000));
INSERT INTO m.t VALUES(6, zeroblob(100000000));
INSERT INTO m.t VALUES(7, zeroblob(100000000));
INSERT INTO m.t VALUES(8, zeroblob(100000000));
INSERT INTO m.t VALUES(9, zeroblob(100000000));
INSERT INTO m.t VALUES(10, zeroblob(100000000));
INSERT INTO m.t VALUES(11, zeroblob(100000000));
INSERT INTO m.t VALUES(12, zeroblob(100000000));
PRAGMA m.page_size;
SELECT count(*), sum(length(x)) FROM m.t;
```

Kept as `regressions/ISSUE_NUMBER.sql`; every CI run checks it.

## Expected (original SQLite)

```
16384
12|1200000000
```

## Actual (ox-sqlite)

```
16384
10|1000000000
Runtime error near line 14: out of memory (7)
Runtime error near line 15: out of memory (7)
```

## Why a user would hit this

An in-memory database with a page size of 16 KB is full at about 1 GB of data. The documented limit is 4 GiB per instance, but only a quarter of that is data here. The same script with 4 KB pages behaves as in SQLite.

## Suspected area

The allocator in `crates/ox-sqlite/src/crt/mod.rs` gives a block over 16 KB whole chunks of 64 KB, and a page of 16384 bytes with its header is just over. This is not #26: every block here is in use.
