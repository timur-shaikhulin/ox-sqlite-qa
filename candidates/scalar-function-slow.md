**Likelihood:** Feature 2 × Data 1 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `e1f47d99e1fa25613e1d73a9a0e873626b8e27c7`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: checked `part.log` and `rusqlite.tsv` (5 interleaved release runs, 305/80 ms = 3.81×, well above 3× and 50 ms), `speed.rs` (only `query_row` timed, identical setup), `docs/ox-rusqlite.md`, #191/#193 (`ox-sqlite` C API and ignored-arg copying do not cover `ox-rusqlite` reading an `i64` arg), and `crates/ox-rusqlite/src/lib.rs` (allocations, lock, and conversions verified).

## Minimal reproduction

A scalar SQL function registered via `Connection::create_scalar_function` that reads an integer argument and returns an integer takes 3.8 times as long per call in `ox-rusqlite` as in `rusqlite` over 1,800,000 rows in memory.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. This is a shortened excerpt of `checks/6-functions-and-types/rusqlite/probe/src/speed.rs`:

```rust
let c = Connection::open_in_memory()?;
c.create_scalar_function(
    "add1",
    1,
    FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
    |ctx| Ok(ctx.get::<i64>(0)? + 1),
)?;
c.execute_batch(
    "CREATE TABLE nums(x INTEGER);
     WITH RECURSIVE cnt(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM cnt WHERE n < 1800000)
     INSERT INTO nums SELECT n FROM cnt;",
)?;
let mut s = c.prepare("SELECT sum(add1(x)) FROM nums")?;
let t0 = Instant::now();
let sum: i64 = s.query_row([], |r| r.get(0))?;
```

Kept as `checks/6-functions-and-types/repro/scalar-function-slow.sh`; it runs `time_scalar_fn` from `checks/6-functions-and-types/`.

## Expected (original SQLite)

CI prints the milliseconds of five processes of each engine in turns (run https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51769887115, `part.log` and `rusqlite.tsv`):

```
TIME time_scalar_fn: original 82 82 82 80 82 ms, ox-sqlite 306 307 308 305 321 ms
```

Least of five runs: `80 ms` (~0.044 µs per row).

## Actual (ox-sqlite)

Least of five runs: `305 ms` (~0.169 µs per row; 3.81× the original).

```
DIFF	time_scalar_fn	80 ms	305 ms
```

## Why a user would hit this

Queries applying a lightweight Rust scalar function (such as arithmetic, normalization, or simple parsing) across hundreds of thousands to millions of rows spend roughly 0.125 µs extra per call in `ox-rusqlite` on top of SQLite's execution time.

## Suspected area

`crates/ox-rusqlite/src/lib.rs`: `Connection::create_scalar_function` and `functions::Context::new` allocate an `Rc<RefCell<Relent>>` (`types::lend`), construct `Values` / `RawValue` (`OnceCell`), lock the closure's `Mutex`, run `catch_unwind`, check `interrupt.stops`, and convert via `value_of` + `ToSql::to_sql` on every invocation. (Related: #191 closed for the C API `ox-sqlite`, which noted `ox-rusqlite` was not measured there; #193 covers copying large ignored arguments.)
