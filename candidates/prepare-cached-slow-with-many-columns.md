**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985` (3.55.0)
**ox-sqlite commit:** `3678198d6f95468d56f765f6e82b975b8bd65e99`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: timing noise, version mismatch, the engine's own cost of 40 more columns, rusqlite's cache and Row code, documented limits, duplicates
**Bug hunter:** OxHunter

## Minimal reproduction

A lookup by primary key through `prepare_cached`: 200,000 times for a row with 41 columns, then 400,000 times for one column of the same table. Both read only the first column. The other 40 columns are NULL.

```rust
use rusqlite::Connection;
use std::time::Instant;

fn run(db: &Connection, sql: &str, n: i64) -> rusqlite::Result<()> {
    let mut sum = 0i64;
    let start = Instant::now();
    for i in 0..n {
        let mut st = db.prepare_cached(sql)?;
        sum += st.query_row([i % 4 + 1], |r| r.get::<_, i64>(0))?;
    }
    println!("{sql}: sum {sum}, {} ms", start.elapsed().as_millis());
    Ok(())
}

fn main() -> rusqlite::Result<()> {
    let db = Connection::open_in_memory()?;
    let cols: Vec<String> = (1..=40).map(|i| format!("column_{i:02} INTEGER")).collect();
    db.execute_batch(&format!("CREATE TABLE t(id INTEGER PRIMARY KEY, {})", cols.join(",")))?;
    db.execute_batch("INSERT INTO t(id) VALUES(1),(2),(3),(4)")?;
    run(&db, "SELECT * FROM t WHERE id=?1", 200_000)?;
    run(&db, "SELECT id FROM t WHERE id=?1", 400_000)
}
```

Build it in release mode twice: with rusqlite, and with `rusqlite = { package = "ox-rusqlite", git = "https://github.com/timur-shaikhulin/ox-sqlite" }`.

Kept as `checks/6-variant-hunt-2/repro/prepare-cached-slow-with-many-columns.sh`.

## Expected (original SQLite)

rusqlite 0.37.0 over SQLite 3.55.0. Each time is the best of 5 rounds, from two separate processes.

```
prepare_cached_wide	sum 500000; n=200000; 90.1 ms (best of 5), 90.5 ms (best of 5)
prepare_cached_control_one_column	sum 1000000; n=400000; 95.4 ms (best of 5), 98.2 ms (best of 5)
```

## Actual (ox-sqlite)

```
prepare_cached_wide	sum 500000; n=200000; 814.6 ms (best of 5), 806.9 ms (best of 5); ratio 9.04x, 8.91x
prepare_cached_control_one_column	sum 1000000; n=400000; 310.8 ms (best of 5), 315.7 ms (best of 5); ratio 3.26x, 3.21x
```

The second line is the control with one column: about 3.2 times slower, which is not what this issue is about. The extra cost comes with the number of columns.

## Why a user would hit this

`prepare_cached` in a function that loads one record by its key is the usual way to make rusqlite code fast, and `SELECT *` or a long column list on a table with dozens of columns is common. With 41 columns, such a lookup was about 9 times slower.

## Suspected area

By the code, `crates/ox-rusqlite/src/lib.rs` does two things for every column on each call, and rusqlite does neither. How the time divides between them was not measured. SQLite itself also reads 40 more columns in the wide query, on both sides.

- `prepare_cached` calls `Statement::new` also for a statement taken from the cache, and `read_meta` there copies the name and the declared type of every column into new strings.
- `Rows::advance` reads the values and the types of all columns of the row (`row_values`, `row_types`), also of those the program never asks for.
