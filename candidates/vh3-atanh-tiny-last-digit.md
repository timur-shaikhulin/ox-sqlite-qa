**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** disputed. The agent that sorted the differences advised against filing: SQLite takes `atanh` from the C library and does not define its last digit. Filed anyway, as low: a query prints another number than SQLite does on the same machine.

## Minimal reproduction

```sql
SELECT 'atanh(1.85e-9)', printf('%!.17g', atanh(1.85e-9));
SELECT 'atanh(2.45e-9)', printf('%!.17g', atanh(2.45e-9));
```

Kept as `regressions/ISSUE_NUMBER.sql` with more values; every CI run checks it.

## Expected (original SQLite)

```
atanh(1.85e-9)|1.85e-09
atanh(2.45e-9)|2.45e-09
```

## Actual (ox-sqlite)

```
atanh(1.85e-9)|1.8500000000000002e-09
atanh(2.45e-9)|2.4500000000000004e-09
```

The difference is in the last digit only.

## Why a user would hit this

Hardly ever: it needs `atanh` of a number near zero and a comparison of all digits. For so small a number the result is the number itself.

## Suspected area

`atanh` in `crates/ox-sqlite/src/crt/posix.rs` (by the code): the formula that fixed #48 has no case of its own for numbers near zero.
