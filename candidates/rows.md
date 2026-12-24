**Bug hunter:** OxSmith

**Likelihood:** Feature 3 × Data 2 × Defaults 3 = 18 (`likelihood:high`).
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer looked for noise, for unfair flags of the C library and for a documented reason. The original built from rusqlite's bundled source takes the same time. Link-time optimisation of ox-rusqlite lowered the ratio of the integers to about 3.7 (all of the reviewer's numbers are of the version before, 0.2.22). The same query stepped through ox-sqlite's own C-like API takes less than half of the time `Rows::next` does.

## Minimal reproduction

The same program runs over rusqlite 0.44.0 with the original SQLite and over ox-rusqlite, both built with `--release`. The table is in memory.

```rust
// CREATE TABLE t(id INTEGER PRIMARY KEY, i INTEGER, s TEXT, r REAL), 1,500,000 rows, s = 'word1000001', ...
let mut s = c.prepare("SELECT s FROM t")?;
let rows = s.query_map([], |r| r.get::<_, String>(0))?;
let bytes: i64 = rows.map(|s| s.map_or(0, |s| s.len() as i64)).sum();
```

This is a short form of the case `time_rows_text`; `time_rows_integer` reads 2,500,000 integers with `rows.next()`.

Kept as `checks/6-fuzz-and-speed/repro/reading-rows.sh` in ox-sqlite-qa.

## Expected (original SQLite)

Milliseconds, the least of five processes, each the least of three runs, in turns with the other engine:

```
time_rows_integer	107 ms
time_rows_text	105 ms
time_rows_four_columns	141 ms
```

## Actual (ox-sqlite)

```
time_rows_integer	458 ms
time_rows_text	383 ms
time_rows_four_columns	427 ms
```

The price is that of giving a row to the program. The same table read inside the engine (`SELECT sum(i) FROM t`, case `time_rows_inside`) takes 61 ms with the original and 109 ms with ox-sqlite, 1.8 times as long. With one column read from each row the ratio is 4.3 and 3.6, with four columns 3.0.

It is about simple scans, where the engine does little for each row. Outside CI the reviewer measured 2.0 to 2.5 times for rows that are sorted, filtered (one in ten kept) or looked up one by one, and 4.5 times for 1000 rows read 1000 times.

## Why a user would hit this

A plain query that gives many rows to the program: an export, a report, loading a table into memory. The time the program itself spends on a row is not in these numbers, so a program that does much with each row sees less of it.

## Suspected area

`Rows::next` and `Row::get` of ox-rusqlite, and entering `sqlite3VdbeExec` anew for each row.
