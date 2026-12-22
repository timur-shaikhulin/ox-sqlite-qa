**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `a927c4b21b1f2b92fc692934d6a8f3ed6bfd80f8`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: build options, JSON parse cache, setup cost, duplicates
**Bug hunter:** OxHunter

## Minimal reproduction

```sql
CREATE TABLE b(body TEXT);
INSERT INTO b VALUES(replace(hex(zeroblob(2000)), '00', 'true,false,null,'));
SELECT length(body) FROM b;
WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<2000) SELECT sum(json_array_length('[' || body || i || ']')) FROM c, b;
```

Kept as `regressions/ISSUE_NUMBER.sql`; every CI run checks it.

## Expected (original SQLite)

```
time: original 141 ms
```

## Actual (ox-sqlite)

```
time: ox-sqlite 830 ms (5.9 times slower)
```

## Why a user would hit this

JSON with many booleans and nulls (feature flags, sparse records, exported tables) is ordinary; the script uses 2000 arrays of 6000 such literals to make the cause measurable. The same function slows down statements with many named parameters: preparing one statement with 7000 of them took 111 ms against 1418 ms, 12.8 times slower (`regressions/ISSUE_NUMBER_params.sql`).

## Suspected area

The runtime's `strncmp` (`crates/ox-sqlite/src/crt/c.rs`) copies both strings into new heap vectors on each call. Callers: the parameter name list (`sqlite3VListNameToNum`, `sqlite3_bind_parameter_index`) and the JSON parser.
