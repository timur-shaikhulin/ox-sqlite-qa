**Likelihood:** Feature 3 × Data 2 × Defaults 3 = 18 (`likelihood:high`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `a927c4b21b1f2b92fc692934d6a8f3ed6bfd80f8`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: setup cost, the cache setting, row length, build options, duplicates
**Bug hunter:** OxHunter

## Minimal reproduction

```sql
CREATE TABLE docs(id INTEGER PRIMARY KEY, body TEXT);
CREATE TABLE n(i INTEGER PRIMARY KEY);
INSERT INTO docs(body) WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<2000) SELECT printf('%06d ', i) || substr(replace(hex(zeroblob(50)), '00', 'Please ship the order to the main office before noon and send the invoice by mail. '), 1, 3880) FROM c;
INSERT INTO n WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<300) SELECT i FROM c;
SELECT count(*) FROM n CROSS JOIN docs WHERE body LIKE '%zebra%';
```

Kept as `regressions/ISSUE_NUMBER.sql`; every CI run checks it.

## Expected (original SQLite)

```
time: original 394 ms
```

## Actual (ox-sqlite)

```
time: ox-sqlite 1412 ms (3.6 times slower)
```

## Why a user would hit this

Searching notes, articles or logs for a word with `LIKE '%word%'` is an everyday query. Here the rows are 3.9 KB long, the first letter of the word does not occur in them, and 2000 rows are searched 300 times; with a letter that is common in the text the effect is smaller.

## Suspected area

The runtime's `strcspn` (`crates/ox-sqlite/src/crt/c.rs`) has a fast path for one stop character only. A case-insensitive `LIKE` always passes two (upper and lower case), and is then scanned one byte at a time.
