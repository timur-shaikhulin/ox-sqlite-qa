**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Noise: every logged run with 20,000 or more statements was over 3 times, nine measurements in eight runs. Version and build: both sides are the same SQLite, both probes are release builds. Harness: same source on both engines, in turns, the script is built outside the timed part; the in-memory case shows the same, so files and VFS do not explain it. Duplicates: only a comment in #26 names the copies, there as a memory problem.

## Minimal reproduction

One call of `execute_batch` with a script of 20,000 or 50,000 short INSERTs in one transaction. `rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. This is an excerpt of the probe:

```rust
c.execute_batch("CREATE TABLE t(x)")?;
let sql = format!("BEGIN;{}COMMIT", "INSERT INTO t VALUES(1);".repeat(n));
// timed:
c.execute_batch(&sql)?;
```

The text has 0.48 MB with 20,000 statements and 1.2 MB with 50,000. The database is a new file with `synchronous=OFF`.

Kept as `checks/6-variant-hunt-4/repro/long-batch-slow.sh`; it runs the cases `time_long_batch` (20,000 statements) and `time_long_batch_50000` of the check's probe.

## Expected (original SQLite)

CI prints one line for each case; here it is split into the time of the original and that of ox-sqlite. Each time is the least of three processes, each with the best of three runs:

```
time_long_batch	128041 us
time_long_batch_50000	770442 us
```

## Actual (ox-sqlite)

```
time_long_batch	1002921 us (78 tenths of the original)
time_long_batch_50000	5219712 us (67 tenths of the original)
```

With 10,000 statements (0.24 MB) the original is below 50 ms, so that case alone would not count as a slowdown. It shows how the time grows: five times as many statements take about 20 times as long, in both engines.

```
time_long_batch_10000	37069 us	256039 us (69 tenths of the original)
```

**The ratio depends on the runner.** The same code gave 3.5 and 7.8 in two CI runs. The runs we looked at:

| Run | ox-sqlite | Case | SQLite | ox-sqlite | Ratio |
| --- | --- | --- | ---: | ---: | ---: |
| [51477315666](https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51477315666) | `65e28de` | 20,000, file | 128.0 ms | 1002.9 ms | 7.8 |
| [51477315666](https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51477315666) | `65e28de` | 50,000, file | 770.4 ms | 5219.7 ms | 6.8 |
| [51474742598](https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51474742598) | `65e28de` | 20,000, file | 112.5 ms | 388.9 ms | 3.5 |
| [51468410107](https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51468410107) | `65e28de` | 30,000, in memory | 189.4 ms | 596.9 ms | 3.15 |
| [51219747040](https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51219747040) | `4257388` | 30,000, in memory | 360.7 ms | 2901.2 ms | 8.04 |
| [51033591173](https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51033591173) | `3678198` | 30,000, in memory | 183.7 ms | 603.1 ms | 3.28 |
| [51037299400](https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51037299400) | `3678198` | 30,000, in memory | 524.5 ms | 2852.1 ms | 5.44 |
| [51040924875](https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51040924875) | `3678198` | 30,000, in memory | 442.1 ms | 2665.2 ms | 6.03 |
| [51044556218](https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51044556218) | `3678198` | 30,000, in memory | 176.6 ms | 582.7 ms | 3.30 |

The rows with 30,000 statements are the case `batch_tail` of `checks/6-variant-hunt-2`: another script, with short text values, and the best of five runs in one process. So the slowdown is not new in 0.2.16. It was above 3 in each of these runs, but on some runners only just: a single run below 3 does not mean that it is fixed.

## Why a user would hit this

A program loads a dump, test data or a large migration by giving the whole file to `execute_batch`. With 50,000 rows this took 5.2 seconds instead of 0.8. Scripts of a few hundred statements are not affected in a way anyone would notice, and a prepared INSERT run many times does not have this cost.

The general slowness of the engine does not explain it. The README says only that the engine is slower than SQLite's C, and `reports/STATUS.md` gives 1.45 times for speedtest1.

## Suspected area

**Measured:** in both engines the time grows almost with the square of the number of statements. In run 51219747040 the original also ran the 30,000 statements in a C loop that passes the text ending with NUL and without a length, so that SQLite does not copy it: 32.0 ms instead of 360.7 ms. So most of the original's time in this case comes from the way rusqlite passes the text, not from running the INSERTs.

**Only read in the code, not measured separately:** what is done with the whole rest of the script for each statement.

- SQLite: one copy. rusqlite passes a pointer and a length, and `sqlite3Prepare` copies the rest (`sqlite3DbStrNDup`), because it does not end with NUL.
- ox-sqlite: two copies, and two times filling with zeros.
  1. `Library::sqlite3_prepare_v3` (`crates/ox-sqlite/src/lib.rs`) copies the rest into the instance's memory (`new_bytes`).
  2. The translated `sqlite3Prepare` copies it again, as in C, because this copy does not end with NUL either.
  3. Both blocks come from `new_chunks` in `crates/ox-sqlite/src/crt/mod.rs`, which fills memory that was used before with zeros (`zero`). The copy then overwrites these zeros.

That is four passes over the rest where C makes one, and three buffers are used instead of two (the script itself and its copies). It would fit a ratio that changes with the runner's caches and memory speed, but this was not tested. In `crates/ox-rusqlite/src/lib.rs` we found no further pass over the rest for each statement: `execute_batch` looks for a NUL once for the whole script, `prepare_part` searches only the statement just prepared for "pragma", and `step_write` does not use the script.

Related, but not the same:

- #26 (closed): a comment there names the same two copies as the reason why a 20 MB script ran out of memory. That was fixed by using freed blocks again; the copies are still made.
- #50, #51, #61, #62, #86 and #37 (closed) are other slow places: comparing and growing strings, reading columns, the interrupt handle, `collation_needed`, opening a connection. None of them is about the length of a script.
- #109 (open) is about memory that stays resident, not about time.
