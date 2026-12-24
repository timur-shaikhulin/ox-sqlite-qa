**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared the quoted lines with the logs of both runs, asked whether the times are noise (all pairs of processes in both runs are over 3 times), read the wrappers of the probe on both sides (they do about the same work) and the four closures, and looked for a documented limit and an older issue. It found that two of the cases also time another call into the library for each callback, which is now said below. It did not run anything again. The bug stood.

## Minimal reproduction

A program gives SQLite a callback that does nearly nothing, and a statement calls it hundreds of thousands to millions of times. With ox-sqlite the statement takes 3.6 to 7.8 times as long as with SQLite. This holds for an SQL function, a collation, the row event of a trace and a progress handler.

The database is in memory. This is an excerpt of the probe, for ox-sqlite, shortened. For the original, the probe does the same through SQLite's C API with callbacks in Rust.

```rust
// CREATE TABLE t(a INTEGER PRIMARY KEY, b);
// WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<ROWS)
//   INSERT INTO t SELECT i, printf('%06d', i*7919%300000) FROM c;

// time_function: id(x) returns its argument, with sqlite3_result_value
// time_collation: |_, a, b| b.cmp(a) as i32
// time_trace_rows: the event SQLITE_TRACE_ROW; the callback adds 1 to a counter
// time_progress: sqlite3_progress_handler with nOps = 1; the callback adds 1 to a counter
```

| Case | Rows | Statement that is timed | Calls in one round |
| --- | --- | --- | --- |
| `time_function` | 1,200,000 | `SELECT count(id(a)), count(id(b)) FROM t` | 2,400,000 |
| `time_collation` | 300,000 | `SELECT max(b) FROM (SELECT b FROM t ORDER BY b COLLATE back LIMIT 100000)` | not counted |
| `time_trace_rows` | 1,200,000 | `SELECT a FROM t` | 1,200,000 |
| `time_progress` | 1,200,000 | `SELECT sum(a) FROM t` | 3,600,010 |

Kept as `checks/6-variant-hunt-5/repro/core-callbacks-slow.sh`; it runs the cases `time_function`, `time_collation`, `time_trace_rows` and `time_progress` of the check's probe.

## Expected (original SQLite)

CI prints one line for each case; here it is split into the part of the original and that of ox-sqlite. Each part has two processes. For each there is the answer, the number of calls the callback counted (in all three rounds; 0 where it does not count) and the time of the best of three rounds in nanoseconds. The check calls it a difference when ox-sqlite takes more than three times as long in both pairs. From run https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51610732702:

```
TIME time_function: ns: original [1200000|1200000] 0	179092261, [1200000|1200000] 0	179047835
TIME time_collation: ns: original [299999] 0	397957414, [299999] 0	407984101
TIME time_trace_rows: ns: original  3600000	101096977,  3600000	101141515
TIME time_progress: ns: original [720000600000] 10800030	110994179, [720000600000] 10800030	111024538
```

## Actual (ox-sqlite)

The rest of the same lines:

```
ox-sqlite [1200000|1200000] 0	977962522, [1200000|1200000] 0	942393780
ox-sqlite [299999] 0	1476800296, [299999] 0	1465980681
ox-sqlite  3600000	421801032,  3600000	439385870
ox-sqlite [720000600000] 10800030	867455588, [720000600000] 10800030	863830738
```

The answers and the numbers of calls are the same; only the time differs. An earlier run of the same cases, https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51609649915, says the same. Its times are shorter, except for SQLite's own in `time_progress`. In milliseconds, first process of each engine:

| Case | SQLite | ox-sqlite | Ratio | Ratio in the earlier run |
| --- | --- | --- | --- | --- |
| `time_function` | 179 | 978 | 5.5 | 4.7 |
| `time_collation` | 398 | 1477 | 3.7 | 3.7 |
| `time_trace_rows` | 101 | 422 | 4.2 | 3.9 |
| `time_progress` | 111 | 867 | 7.8 | 4.8 |

Computed from these numbers, ox-sqlite needs 210 to 333 ns more for each call of the function, the trace and the progress handler (124 to 187 ns in the earlier run). This includes what the engine itself is slower at, because no case runs the same statement without the callback. In two cases it also includes one more call into the library for each callback: the function calls `sqlite3_result_value`, and the trace case calls `sqlite3_step` for each row. In ox-sqlite these calls have a cost of their own, which was not measured. The progress handler has no such call.

Two more callbacks are measured in the same runs and stay under 3 times: an aggregate (2.9 and 2.6 times) and an update hook (2.6 and 2.4 times). They are not part of this report.

## Why a user would hit this

A program has an SQL function or a collation of its own, for example for the order of a language, and uses it over a large table. It is called for each row or each comparison, so the cost of a call adds up: by the numbers above, some tenths of a second for a million calls. With a few thousand calls nobody notices it. When the callback does more work of its own, the ratio is smaller; here it does nearly nothing.

The other two cases are less usual: a trace of every row, and a progress handler that is called at every step (`nOps` = 1). With a usual `nOps` of 1000 or more it is called so rarely that this does not matter.

The README says that the engine is slower than SQLite's C. `reports/STATUS.md` gives 1.45 times for speedtest1.

## Suspected area

By the code, not measured separately: the closures that `sqlite3_create_function_v2`, `sqlite3_create_collation_v2`, `sqlite3_trace_v2` and `sqlite3_progress_handler` make in `crates/ox-sqlite/src/lib.rs`. All four do the same around each call of the program's callback:

- the whole state of the library (`Runtime`) is moved out of its place, a new empty one is made for the time of the call, and afterwards they are changed back (`Library::lent`, `Runtime::empty`, `Library::given_back`);
- the callback runs under `catch_unwind`.

SQLite calls a function pointer. Two of them do something more: for a collation both texts are copied into a new `Vec` for each comparison, and for a function the list of its arguments is. How much of the time each step takes was not measured, nor how much of the collation case is the sort itself.

ox-rusqlite's functions and collations go through the same closures, but they were not measured in these cases.

Related, but not the same: #86 (closed) was the copy of the whole instance at each call of a `collation_needed` callback. That is fixed. What was left there, 3.9 times, was not reported again because a program calls that callback once for each collation it does not know.
