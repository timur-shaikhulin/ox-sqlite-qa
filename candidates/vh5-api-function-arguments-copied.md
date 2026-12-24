**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared the quoted lines with the CI log, read the probe and the way of an argument on both sides, asked how much of the time is only the call itself (the earlier run, with 20,000 bytes, fits the estimate below), and looked for a documented limit and an older issue. It did not run anything again. The bug stood.

## Minimal reproduction

An SQL function of the program gets a text of 5000 bytes and does not look at it. rusqlite does not touch the text. ox-rusqlite copies every argument before it calls the function. The case calls it 5,000,000 times with the same text.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. This is an excerpt of the probe.

```rust
let c = Connection::open_in_memory()?;
c.execute_batch("CREATE TABLE n(i INTEGER PRIMARY KEY); CREATE TABLE t(b)")?;
// n has the numbers 1 to 5000000, t one row: printf('%.*c', 5000, 'x')
c.create_scalar_function("f", 1, FunctionFlags::SQLITE_UTF8, |x| Ok(x.len() as i64))?;
// timed, the best of three (x.len() is the number of arguments):
// SELECT sum(f((SELECT b FROM t))) FROM n
```

Kept as `checks/6-variant-hunt-5/repro/api-function-arguments-copied.sh`; it runs the case `time_long_function_ignores_argument` of the check's probe.

## Expected (original SQLite)

CI prints one line with both times, here in full (run https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51610732702):

```
TIME time_long_function_ignores_argument: original 147933 us, ox-sqlite 6009849 us
```

0.15 s, about 0.03 us for each call.

## Actual (ox-sqlite)

```
DIFF	time_long_function_ignores_argument	the original's time	more than 3 times the original's time
```

6.0 s, about 1.2 us for each call: 41 times as long. Each side is a release build. The time is the least of three processes, each with the best of three rounds; the two engines take turns. The check calls it a difference when ox-sqlite takes more than three times as long and at least 20 ms more. An earlier run (51609649915), with fewer calls and larger sizes, gave the same verdict, but the original needed less than 50 ms there.

Not all of this is the copy. A call of a program's callback has a cost of its own in ox-sqlite, also for small values (reported separately). No case here has a small argument, so the two cannot be told apart by this case alone. Two more cases of the same run show how it grows with the value. There the text has 1,000,000 bytes and the function is called 3000 times. In the second case it reads the first byte through `get_raw`:

```
TIME time_function_ignores_large_argument: original 128 us, ox-sqlite 409107 us
TIME time_function_reads_first_byte: original 144 us, ox-sqlite 408928 us
```

That is about 136 us for each call, against 0.05 us or less. The original is far too short there to count by itself. If the cost grows evenly with the size, the copy is about 0.7 of the 1.2 us at 5000 bytes. This is an estimate, not a measurement.

## Why a user would hit this

A function that needs only a little of a large value: it reads the header of a stored picture or document, or looks at one argument and ignores the others, over many rows. CI shows it for values of 5000 bytes and 1 MB. For short values the copy hardly matters, by the estimate above.

A function that reads the whole value has work of its own, so the ratio is smaller. That was not measured.

## Suspected area

By the code: `Context::new` in `crates/ox-rusqlite/src/lib.rs` calls `types::Values::new`, and that calls `value_of` for each argument, which copies a text or a blob into a new `Vec`. This happens before the program's function runs, whether it asks for the value or not. In rusqlite `Context::get_raw` lends SQLite's own memory, and only when it is called. The arguments of an aggregate's step go through the same `Context::new`; that was not measured.

Related, but not the same: #62 (closed) was the columns of a result row, which were all read before the program asked for them.
