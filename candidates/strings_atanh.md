**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `a927c4b21b1f2b92fc692934d6a8f3ed6bfd80f8`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: last-digit noise of the C library (the error reaches the 8th decimal), undefined behaviour, duplicates
**Bug hunter:** OxHunter

## Minimal reproduction

```sql
SELECT atanh(-0.9), atanh(0.9);
SELECT atanh(-0.99), atanh(0.99);
SELECT atanh(-0.9999), atanh(0.9999);
SELECT atanh(-0.999999999), atanh(0.999999999);
SELECT round(atanh(-0.999999999), 6), round(atanh(0.999999999), 6);
SELECT atanh(-0.9) = -atanh(0.9), atanh(-0.999) = -atanh(0.999);
SELECT round(atanh(-0.999999999999), 4), round(atanh(0.999999999999), 4);
```

Kept as `regressions/ISSUE_NUMBER.sql`; every CI run checks it.

## Expected (original SQLite)

```
-1.4722194895832204|1.4722194895832204
-2.6466524123622457|2.6466524123622457
-4.9517187756430978|4.9517187756430978
-10.708206522644144|10.708206522644144
-10.708207|10.708207
1|1
-14.1621|14.1621
```

## Actual (ox-sqlite)

```
-1.4722194895832208|1.4722194895832204
-2.6466524123622439|2.6466524123622457
-4.9517187756432017|4.9517187756430978
-10.708206578405299|10.708206522644144
-10.708207|10.708207
0|0
-14.1622|14.1621
```

## Why a user would hit this

Anyone who calls `atanh()` with a negative number (statistics, the Fisher transformation of a correlation) gets slightly different numbers, worse the closer the argument is to -1. `atanh(-x)` is not `-atanh(x)`.

## Suspected area

`atanh` in `crates/ox-sqlite/src/crt/posix.rs` uses the Rust standard library's own formula, not the C library's function.
