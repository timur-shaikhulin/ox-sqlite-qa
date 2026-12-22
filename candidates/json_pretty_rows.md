**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `b235bf8e6396d8ec7cf810352f3dc21a53626362`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: build options, the JSON parse cache (it hides the cost in `json_extract` here; `json_valid` parses every row), duplicates
**Bug hunter:** OxHunter

## Minimal reproduction

```sql
CREATE TABLE t(doc TEXT);
WITH RECURSIVE k(j) AS (VALUES(1) UNION ALL SELECT j+1 FROM k WHERE j < 40), d(p) AS MATERIALIZED (SELECT json_pretty(json_object('x', 1, 'items', json_group_array(json_object('id', j, 'name', 'item' || j, 'ok', 1)))) FROM k), c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i < 5000) INSERT INTO t SELECT p FROM d, c;
SELECT count(*), sum(json_extract(doc, '$.x')), max(length(doc)) FROM t;
SELECT sum(json_valid(doc)) FROM t;
```

Kept as `regressions/ISSUE_NUMBER.sql`; every CI run checks it.

## Expected (original SQLite)

```
time: original 79 ms
```

## Actual (ox-sqlite)

```
time: ox-sqlite 377 ms (4.8 times slower)
```

## Why a user would hit this

Pretty-printed or hand-written JSON stored in a text column (settings, API responses, exported documents) is ordinary data. The documents here are 3.7 KB each. By the code the cost should grow with the square of the document size. A scenario with one space after each comma and 6 KB arrays took 146 ms against 2754 ms, 19 times slower.

## Suspected area

The runtime's `strspn` (`crates/ox-sqlite/src/crt/c.rs`) first looks for the end of the whole string, then counts the span. The JSON parser calls it for nearly each run of white space, so each run costs a pass over the rest of the document.
