**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916` (3.55.0)
**ox-sqlite commit:** `777673838b67f50f1b4526739cd6e19484f79033`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (allocator code and arithmetic, version and build options, harness, the documented 4 GiB limit, duplicates)

Large values of many different sizes use up an instance's memory, although only one value (two buffers, about 200 MB) is alive at a time: a freed large block is reused only for the same number of 64 KiB units, so each new such size takes new memory until the instance's 4 GiB is full. SQLite runs all the statements. The README's 4 GiB limit does not cover this, because nearly all of it is free.

## Minimal reproduction

```sql
SELECT 100000000, length(zeroblob(100000000)||x'00');
SELECT 100131072, length(zeroblob(100131072)||x'00');
SELECT 100262144, length(zeroblob(100262144)||x'00');
SELECT 100393216, length(zeroblob(100393216)||x'00');
SELECT 100524288, length(zeroblob(100524288)||x'00');
SELECT 100655360, length(zeroblob(100655360)||x'00');
SELECT 100786432, length(zeroblob(100786432)||x'00');
SELECT 100917504, length(zeroblob(100917504)||x'00');
SELECT 101048576, length(zeroblob(101048576)||x'00');
SELECT 101179648, length(zeroblob(101179648)||x'00');
SELECT 101310720, length(zeroblob(101310720)||x'00');
SELECT 101441792, length(zeroblob(101441792)||x'00');
SELECT 101572864, length(zeroblob(101572864)||x'00');
SELECT 101703936, length(zeroblob(101703936)||x'00');
SELECT 101835008, length(zeroblob(101835008)||x'00');
SELECT 101966080, length(zeroblob(101966080)||x'00');
SELECT 102097152, length(zeroblob(102097152)||x'00');
SELECT 102228224, length(zeroblob(102228224)||x'00');
SELECT 102359296, length(zeroblob(102359296)||x'00');
SELECT 102490368, length(zeroblob(102490368)||x'00');
SELECT 102621440, length(zeroblob(102621440)||x'00');
SELECT 102752512, length(zeroblob(102752512)||x'00');
```

Every statement builds one value of about 100 MB and frees it. The sizes differ by 128 KiB from one statement to the next.

Kept as `regressions/ISSUE_NUMBER.sql`; every CI run checks it.

## Expected (original SQLite)

```
exit code 0; every statement prints its row, the last two:
102621440|0
102752512|0
```

## Actual (ox-sqlite)

```
exit code 1; the rows up to 102621440|0, then:
Runtime error near line 22: out of memory (7)
```

In the run that found it, a control with 40 values of one size (100 MB) gave identical results, and 390 values growing from 1 MB to 40 MB in steps of 100 kB failed on ox-sqlite from 20.7 MB on, while SQLite ran all of them.

## Why a user would hit this

A long-running program that handles values of about 15 MB or more in many different sizes (by the code; only `zeroblob(n)||x'00'` was run). The memory belongs to the instance: in `ox-rusqlite` that is shared by all connections of one database file, so it stays used until all of them are closed (by the code, not reproduced).

## Suspected area

`crates/ox-sqlite/src/crt/mod.rs`, the runtime's heap (copied from oxlift): `try_block` reuses a freed large block only from `large_free` for the same number of chunks, `release` does not merge neighbouring free blocks, and `brk` never goes down.
