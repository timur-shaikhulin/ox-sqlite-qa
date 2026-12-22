**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `b235bf8e6396d8ec7cf810352f3dc21a53626362`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: timing noise (3.2 to 3.4 times in three runs), sanitizer, duplicates
**Bug hunter:** OxHunter

## Minimal reproduction

```sql
SELECT octet_length(printf('%-999999999.999000000c','x'));
```

Kept as `regressions/ISSUE_NUMBER.sql`; every CI run checks it.

## Expected (original SQLite)

```
time: original 515 ms
```

## Actual (ox-sqlite)

```
time: ox-sqlite 1743 ms (3.4 times slower)
```

## Why a user would hit this

Only with a hand-crafted format: `%c` with a width and a precision close to one billion.

## Suspected area

Probably the copies made while one string grows to about 1 GB (`realloc` in `crates/ox-sqlite/src/crt/mod.rs`); not measured separately.
