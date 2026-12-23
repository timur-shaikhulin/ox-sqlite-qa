**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 1 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Documented 4 GiB limit, duplicates #26 and #49, allocator code (small slots go back only to their own size class), both SQL outputs in suite.log, the same-size control (SAME), block-count arithmetic.

## Minimal reproduction

An in-memory database of 2.5 GB is filled and detached. A statement that worked before it now runs out of memory.

```sql
SELECT length(zeroblob(900000000)||x'00');
ATTACH ':memory:' AS m;
CREATE TABLE m.t(x);
WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i<25) INSERT INTO m.t SELECT zeroblob(100000000) FROM c;
SELECT count(*), sum(length(x)) FROM m.t;
DETACH m;
SELECT length(zeroblob(900000000)||x'00');
SELECT 'still here';
```

The first line is the control: the same statement works while the memory is new. The `DETACH` matters: without it the database is still there, and the script only shows the documented limit of 4 GiB.

Kept as `regressions/ISSUE_NUMBER.sql`; every CI run checks it.

## Expected (original SQLite)

```
0
25|2500000000
0
still here
```

## Actual (ox-sqlite)

```
0
25|2500000000
still here
Runtime error near line 7: out of memory (7)
```

Variants with the same cause, from the same CI run:

- A second in-memory database with another page size. Script `vh3-memory-freed-pages-other-page-size.sql`: 25 values of 100 MB in a database with 4 KB pages, `DETACH`, then 20 such values in a database with 8 KB pages. SQLite answers the last query with `20|2000000000`, ox-sqlite with `0|` and `Runtime error near line 11: out of memory (7)`.
- The C API alone (check 6's probe): 215,000 blocks of 14,000 bytes from `sqlite3_malloc64` are all freed. Then one block of 1,500,000,000 bytes, or up to 100,000 blocks of 13,000 bytes, are asked for. In each row the original is first, ox-sqlite second:

```
freed_small_blocks_then_one_large	first=215000 then_one_large_block: large=true	first=215000 then_one_large_block: large=false
freed_small_blocks_then_other_size	first=215000 then_other_size: blocks=100000	first=215000 then_other_size: blocks=47104
```

The control is the same on both sides. The freed blocks are used again for blocks of the same size class:

```
control_freed_small_blocks_then_same_size	first=215000 then_same_size: blocks=215000	first=215000 then_same_size: blocks=215000
```

The README's limit of 4 GiB does not cover this: in the probe's case with one large block, nothing is in use when the second allocation fails.

## Why a user would hit this

A program loads a large data set into an attached in-memory database, detaches it, and goes on with something else in the same instance: another page size, or a large value. The data must be large (2.5 GB here), because it only fails when the freed memory is needed again.

## Suspected area

By the code: the heap in `crates/ox-sqlite/src/crt/mod.rs`. `release` puts a freed block of up to 16 KB on the list of its size class (`bins`), and `try_block` takes it from there only for a block of that class. Its chunks never go back to the free runs that large blocks and other classes take from (`free_chunks` is called for large blocks only).

Related: #26 was the same symptom for freed large blocks. That is fixed, and its scripts pass. This is the part for small blocks, which hold the database pages. #49 was about memory in use, not freed memory.
