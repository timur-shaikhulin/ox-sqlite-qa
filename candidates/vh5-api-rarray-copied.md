**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 1 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared the quoted lines with the CI log, read the probe and counted the copies in the code, asked how much of the time is only the callbacks of the table, and asked whether the comment quoted at the end makes this a documented limit. It names the copy at a bind, but not its cost, nor the copies at each scan. It did not run anything again. The bug stood.

## Minimal reproduction

`rarray(?1)` (feature `array`) makes a table of an `Rc<Vec<Value>>` given as a parameter. rusqlite passes the pointer. ox-rusqlite copies all the values when the parameter is bound, and again each time the table is scanned. When a statement reads only the first values, nearly all of that work is for nothing.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. This is an excerpt of the probe.

```rust
rusqlite::vtab::array::load_module(&c)?;
let a: Rc<Vec<Value>> = Rc::new((0..100).map(Value::Integer).collect());

// time_long_array_bound, timed, the best of three:
let mut s = c.prepare("SELECT value FROM rarray(?1) LIMIT 1")?;
for _ in 0..500_000 {
    let n: i64 = s.query_row([a.clone()], |r| r.get(0))?;
}

// time_long_array_scanned: n has the numbers 1 to 1500000. One bind, and
// one scan for each row of n; each scan reads one value. Timed the same way:
// SELECT count((SELECT value FROM rarray(?1) WHERE value >= n.i * 0 LIMIT 1)) FROM n
```

Kept as `checks/6-variant-hunt-5/repro/api-rarray-copied.sh`; it runs the cases `time_long_array_scanned` and `time_long_array_bound` of the check's probe.

## Expected (original SQLite)

CI prints one line for each case with both times, here in full (run https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51610732702):

```
TIME time_long_array_scanned: original 117403 us, ox-sqlite 4709548 us
TIME time_long_array_bound: original 97180 us, ox-sqlite 2314685 us
```

About 0.08 us for a scan, and 0.2 us for binding the array and running the statement.

## Actual (ox-sqlite)

```
DIFF	time_long_array_scanned	the original's time	more than 3 times the original's time
DIFF	time_long_array_bound	the original's time	more than 3 times the original's time
```

About 3.1 us for a scan (40 times as long) and 4.6 us for a bind and a run (24 times). Each side is a release build. The time is the least of three processes, each with the best of three rounds; the two engines take turns. The check calls it a difference when ox-sqlite takes more than three times as long and at least 20 ms more. An earlier run (51609649915), with fewer calls and larger sizes, gave the same verdict, but the original needed less than 50 ms there.

Not all of this is the copy. The table's own callbacks (open, filter, column and others) have a cost for each call in ox-sqlite, whatever the size of the array. With 100 values that may be more than half of the time in the first case, by the estimate below. How it grows with the array is seen in two more cases of the same run, with 100,000 values, 300 scans and 500 binds:

```
TIME time_array_scanned_many_times: original 33 us, ox-sqlite 390371 us
TIME time_array_bound_many_times: original 98 us, ox-sqlite 2105787 us
```

That is 1.3 ms for each scan and 4.2 ms for each bind and run, to read one value. In rusqlite both stay at about 0.1 to 0.2 us, as with 100 values. The original is far too short there to count by itself. For a scan it is about 13 ns for each value of the array, so about 1.3 of the 3.1 us with 100 values. This is an estimate, not a measurement.

## Why a user would hit this

`rarray` is the usual way in rusqlite to give a list of any length to a statement. The copy matters when the list is long and the statement reads little of it, or when it is inside a subquery that is run again for each outer row. The cases are made to show this: they read one value of each scan. A plain `WHERE id IN rarray(?1)`, which reads every value once, has other work for each value in both engines, so the ratio should be smaller. That was not measured. A list of a few values used now and then costs microseconds.

## Suspected area

By the code, in `crates/ox-rusqlite/src/lib.rs`:

- where a parameter is bound, `ToSqlOutput::Array` gives `bind_pointer` a clone of the whole `Vec<Value>`;
- the `xFilter` closure of the virtual tables clones the array it finds in an argument, and `ArrayTabCursor::filter` clones that once more. So each scan makes two copies.

The documentation comment of the type `Array` says so for the first: "The statement binds a copy of them: the library holds no `Rc`." "Differences from rusqlite" in `docs/ox-rusqlite.md` does not name it. In rusqlite (`src/vtab/array.rs`) the cursor keeps a reference to the program's own array.
