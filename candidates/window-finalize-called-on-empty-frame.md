**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `e1f47d99e1fa25613e1d73a9a0e873626b8e27c7`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: checked `rusqlite.tsv`, `part.log`, `docs/ox-rusqlite.md`, `crates/ox-rusqlite/src/lib.rs`, `functions.rs`, `coverage.md`, and `PLAN.md` (`rusqlite v0.44.0`, SQLite 3.55.0, deterministic `DIFF` across two runs, not documented or previously filed, `create_window_function` reuses `final_fn` without skipping `acc_key == 0`).

## Minimal reproduction

When a `WindowAggregate` registered via `Connection::create_window_function` is evaluated over a window partition in which `step` (and therefore `init`) is never called—because every row's frame is empty (such as `ROWS BETWEEN 3 FOLLOWING AND 4 FOLLOWING`, a 1-row partition with `ROWS BETWEEN 2 PRECEDING AND 1 PRECEDING`, or `FILTER (WHERE ...)` matching zero rows)—`rusqlite 0.44.0` calls `value(None)` for each row and does not call `finalize`. `ox-rusqlite` calls `value(None)` and then calls `finalize(ctx, None)` at the end of each such partition.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. Below is a condensed form of the cases in `checks/6-functions-and-types/rusqlite/probe/src/functions.rs`:

```rust
let c = Connection::open_in_memory()?;
c.execute_batch("CREATE TABLE t(p INTEGER, id INTEGER, x INTEGER); INSERT INTO t VALUES (1,1,10),(2,1,20),(2,2,30);")?;
c.create_window_function("tw", 1, FunctionFlags::SQLITE_UTF8, WinAgg(TraceAgg::new(&log, FailAt::None)))?;

// 1) All rows in partition have empty frame (in probe: separate 4-row table with WHERE id <= 2):
// SELECT id, tw(x) OVER (ORDER BY id ROWS BETWEEN 3 FOLLOWING AND 4 FOLLOWING) FROM t WHERE p = 2
// 2) Partition p=1 has 1 row with empty frame; p=2 steps on row 2:
// SELECT p, id, tw(x) OVER (PARTITION BY p ORDER BY id ROWS BETWEEN 2 PRECEDING AND 1 PRECEDING) FROM t ORDER BY p, id
// 3) FILTER matches 0 rows in the partition:
// SELECT id, tw(x) FILTER (WHERE x > 100) OVER (ORDER BY id) FROM t WHERE p = 2 ORDER BY id
```

Kept as `checks/6-functions-and-types/repro/window-finalize-called-on-empty-frame.sh`; it runs `win_empty_start_and_end_frames` and `win_empty_partition_and_filter` from `checks/6-functions-and-types/`.

## Expected (original SQLite)

From run https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51769887115 (`rusqlite.tsv`, `original` column):

```
win_empty_start_and_end_frames: pre=Integer(1),Null ; Integer(2),Integer(10) ; Integer(3),Integer(30) ; Integer(4),Integer(50) [val#1:None | init:1 | step#1(Integer(10)) | val#2:Some(10/1) | step#2(Integer(20)) | val#3:Some(30/2) | inv#1(Integer(10)) | step#3(Integer(30)) | val#4:Some(50/2) | fin:Some(50/2) | drop:acc1] ; fol=Integer(1),Integer(50) ; Integer(2),Integer(70) ; Integer(3),Integer(40) ; Integer(4),Null [init:2 | step#4(Integer(20)) | step#5(Integer(30)) | val#5:Some(50/2) | inv#2(Integer(20)) | step#6(Integer(40)) | val#6:Some(70/2) | inv#3(Integer(30)) | val#7:Some(40/1) | inv#4(Integer(40)) | val#8:Some(0/0) | fin:Some(0/0) | drop:acc2] ; all_empty=Integer(1),Null ; Integer(2),Null [val#9:None | val#10:None]
win_empty_partition_and_filter: part=Integer(1),Integer(1),Null ; Integer(2),Integer(1),Null ; Integer(2),Integer(2),Integer(20) [val#1:None | val#2:None | init:1 | step#1(Integer(20)) | val#3:Some(20/1) | fin:Some(20/1) | drop:acc1] ; flt=Integer(1),Null ; Integer(2),Null [val#4:None | val#5:None] ; empty= []
```

## Actual (ox-sqlite)

From the same run (`rusqlite.tsv`, `ox-sqlite` column):

```
win_empty_start_and_end_frames: pre=Integer(1),Null ; Integer(2),Integer(10) ; Integer(3),Integer(30) ; Integer(4),Integer(50) [val#1:None | init:1 | step#1(Integer(10)) | val#2:Some(10/1) | step#2(Integer(20)) | val#3:Some(30/2) | inv#1(Integer(10)) | step#3(Integer(30)) | val#4:Some(50/2) | fin:Some(50/2) | drop:acc1] ; fol=Integer(1),Integer(50) ; Integer(2),Integer(70) ; Integer(3),Integer(40) ; Integer(4),Null [init:2 | step#4(Integer(20)) | step#5(Integer(30)) | val#5:Some(50/2) | inv#2(Integer(20)) | step#6(Integer(40)) | val#6:Some(70/2) | inv#3(Integer(30)) | val#7:Some(40/1) | inv#4(Integer(40)) | val#8:Some(0/0) | fin:Some(0/0) | drop:acc2] ; all_empty=Integer(1),Null ; Integer(2),Null [val#9:None | val#10:None | fin:None]
win_empty_partition_and_filter: part=Integer(1),Integer(1),Null ; Integer(2),Integer(1),Null ; Integer(2),Integer(2),Integer(20) [val#1:None | fin:None | val#2:None | init:1 | step#1(Integer(20)) | val#3:Some(20/1) | fin:Some(20/1) | drop:acc1] ; flt=Integer(1),Null ; Integer(2),Null [val#4:None | val#5:None | fin:None] ; empty= []
```

## Why a user would hit this

A `WindowAggregate` implementation that tracks partition completions, mutates shared state in `finalize`, or asserts `acc.is_some()` in `finalize` sees an unexpected `finalize(ctx, None)` call—and can panic or corrupt per-partition state—whenever a partition has only empty frames (such as `ROWS BETWEEN 2 PRECEDING AND 1 PRECEDING` on a 1-row partition or `FILTER (WHERE ...)` matching no rows).

## Suspected area

`crates/ox-rusqlite/src/lib.rs`: `Connection::create_window_function` passes `final_fn` as `xFinal`, and `final_fn` invokes `aggr.finalize(c, acc)` even when `acc_key` returns `0` (`acc` is `None`, i.e., `step_fn` never initialized a non-zero key in `aggregate_context`). In `rusqlite 0.44.0`, `xFinal` for window functions skips `finalize` when no accumulator was allocated.
