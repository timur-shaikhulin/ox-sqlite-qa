**Bug hunter:** OxSmith

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `cf5a6603c337972bb8fc6d12b0b1d1b35c1d8f08`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared every quoted time, ratio and time per row with the CI log and the probe, asked whether the times are noise (the fastest ox-sqlite process still takes at least 3.6 times as long as the slowest original), read both variants of the program's own table, both crates' modules, the build flags and what is inside the timed part, and looked for a documented limit and an older issue. It did not run anything again and corrected the wording. The bug stood.

A query over many rows of a virtual table takes several times as long in ox-rusqlite as in rusqlite: 10 to 12 times over `generate_series`, 9 times over an array bound to `rarray`, 5 times over a csv file and 3.7 times over a table that the program writes itself (`VTab`), when two columns are read.

## Minimal reproduction

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. This is an excerpt of the probe:

```rust
let c = Connection::open_in_memory()?;
vtab::series::load_module(&c)?;
vtab::array::load_module(&c)?;
// timed, one of them in each process, the statement prepared and the array bound before, the least of three runs:
"SELECT count(*) FROM generate_series(1, 8000000)"                      // time_series_count
"SELECT sum(value) FROM generate_series(1, 5000000)"                    // time_series_sum
"SELECT count(*) FROM generate_series(1, 5000000) WHERE value % 7 = 3"  // time_series_where
"SELECT sum(value) FROM rarray(?1)"             // time_array_sum: 4,000,000 integers
"SELECT sum(length(value)) FROM rarray(?1)"     // time_array_lengths: 2,000,000 short texts
"SELECT sum(length(c1) + length(c3)) FROM v"    // time_csv_lengths: a csv file of 800,000 lines
"SELECT sum(a + length(b)) FROM v"              // time_own_columns: the program's own table, 1,000,000 rows in memory
```

Kept as `checks/6-table-modules/repro/table-rows-slow.sh`; it runs these seven cases. The program's own table is `checks/6-table-modules/rusqlite/probe/src/own.rs`.

## Expected (original SQLite)

CI prints one line for each case with the milliseconds of five processes of each engine, in turns. The lines of these seven cases (run https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51699019548):

```
TIME time_series_count: original 61 61 61 61 61 ms, ox-sqlite 726 726 728 727 720 ms
TIME time_series_sum: original 79 72 81 77 72 ms, ox-sqlite 757 737 732 738 737 ms
TIME time_series_where: original 80 74 74 79 81 ms, ox-sqlite 769 762 762 757 771 ms
TIME time_array_sum: original 69 70 69 72 71 ms, ox-sqlite 615 600 600 598 596 ms
TIME time_array_lengths: original 65 65 64 64 64 ms, ox-sqlite 593 588 591 592 587 ms
TIME time_csv_lengths: original 91 90 90 91 89 ms, ox-sqlite 457 457 458 462 456 ms
TIME time_own_columns: original 122 122 124 124 122 ms, ox-sqlite 451 451 455 475 452 ms
```

## Actual (ox-sqlite)

The least of the five processes of each engine; the ratios are of these.

```
DIFF	time_series_count	61 ms	720 ms
DIFF	time_series_sum	72 ms	732 ms
DIFF	time_series_where	74 ms	757 ms
DIFF	time_array_sum	69 ms	596 ms
DIFF	time_array_lengths	64 ms	587 ms
DIFF	time_csv_lengths	89 ms	456 ms
DIFF	time_own_columns	122 ms	451 ms
```

For one row: `generate_series` 0.09 to 0.15 µs instead of 0.01 to 0.015 µs, an integer of an array 0.15 µs instead of 0.02 µs, a text of an array 0.29 µs instead of 0.03 µs, a csv line 0.57 µs instead of 0.11 µs, a row of the program's own table 0.45 µs instead of 0.12 µs (on both sides this includes a copy of all rows that the table's `filter` makes).

A `count(*)` over the csv file (46 ms and 114 ms) or over the program's own table (80 ms and 164 ms), and the sum of one of its columns (90 ms and 230 ms), stay under the check's limit of three times and are not part of this issue.

In 300 generated programs for each of the four kinds of tables the results are the same on both sides; the answers of the timed queries are not compared.

The README says that the safety costs speed, but gives no such number for virtual tables.

## Why a user would hit this

A program that shows its own data to SQL by a virtual table (a log, a file format, a collection in memory), or passes a list of ids with `rarray(?1)` or generates dates or numbers with `generate_series`, and then sums, filters or joins them. It is noticed with about a million rows or more: 0.1 to 0.5 s more for each million.

## Suspected area

By the code, not measured separately: what is done around each call of a table's method. In `Connection::create_module` (ox-rusqlite) each call locks the module's state and looks for its cursor in a `HashMap`; below it, the closures of `sqlite3_create_module_v2` (ox-sqlite) wrap each call once more. Each row makes at least two calls (`xNext`, `xEof`) and one more for each column read. How much is the engine itself was not measured.

Related, but not the same: #202 (an array is copied at each bind; the bind is not timed here), #193 (calls of a scalar function), #191 (closed: other callbacks; a comment there gives 1.6 µs against 0.018 µs for a row of `rarray` in 0.2.22).
