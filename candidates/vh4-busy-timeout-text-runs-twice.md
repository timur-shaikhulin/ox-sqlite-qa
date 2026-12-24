**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: A probe mistake (f is counted per statement; controls without both words give 1), a documented limit, duplicates #94, #56 and #27, and the explanation. BusyUse::of searches the whole text, comments included. step_waiting steps, resets and steps again in showing_timeout, and once more with a handler. step_code uses step_write only for BusyUse::Plain. The control create_table_as_waits_for_reader is SAME by the case counts.

## Minimal reproduction

A user function `f()` counts its calls and returns 1. `rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// 1. busy_timeout_text_calls_function: how often is f called by each?
for sql in [
    "SELECT f() FROM pragma_busy_timeout",
    "SELECT f(), 'pragma busy_timeout'",
    "SELECT f(), 'pragma wal_checkpoint'",
    "SELECT f() -- PRAGMA busy_timeout",
    "SELECT f() AS busy_timeout",
    "SELECT f()",
] {
    c.query_row(sql, [], |r| r.get::<_, i64>(0))?;
}
// busy_timeout_text_calls_function_with_handler: the same after
// c.busy_handler(Some(|_| false))

// 2. busy_timeout_pragma_events
let mut s = c.prepare("PRAGMA busy_timeout")?;
s.query_row([], |r| r.get::<_, i64>(0))?;
s.get_status(StatementStatus::Run); // 1?

// 3. create_table_as_with_busy_timeout_text_waits_for_reader: another
//    connection reads in a transaction and ends it after 200 ms
c.execute_batch("CREATE TABLE u AS SELECT f() a, 'pragma busy_timeout' b")?;
// was f called once?
```

Kept as `checks/6-variant-hunt-4/repro/busy-timeout-text-runs-twice.sh`; it runs the four cases below of the check's probe.

## Expected (original SQLite)

The value of the original in each CI row (case, value):

```
busy_timeout_pragma_events	5000 run=1 [stmt PRAGMA busy_timeout | row | profile]
busy_timeout_text_calls_function	1:calls=1 1:calls=1 1:calls=1 1:calls=1 1:calls=1 1:calls=1 
busy_timeout_text_calls_function_with_handler	1:calls=1 1:calls=1 1:calls=1 1:calls=1 1:calls=1 1:calls=1 
create_table_as_with_busy_timeout_text_waits_for_reader	() f_called_once=true rows=1
```

## Actual (ox-sqlite)

```
busy_timeout_pragma_events	5000 run=2 [stmt PRAGMA busy_timeout | row | profile]
busy_timeout_text_calls_function	1:calls=2 1:calls=2 1:calls=1 1:calls=2 1:calls=1 1:calls=1 
busy_timeout_text_calls_function_with_handler	1:calls=3 1:calls=3 1:calls=1 1:calls=3 1:calls=1 1:calls=1 
create_table_as_with_busy_timeout_text_waits_for_reader	() f_called_once=false rows=1
```

In the first two rows the six numbers belong to the six statements, in order. `SELECT f(), 'pragma busy_timeout'` and `SELECT f() -- PRAGMA busy_timeout` have nothing to do with the busy timeout; the text alone makes the difference. With a busy handler set, `f` is called three times. By the code this concerns statements that only read; a write with such a text is repeated only while it waits for a lock (the last row, where CI shows only that `f` was not called once).

The results of the statements are the same on both sides. The case `create_table_as_waits_for_reader`, which is case 3 with the text `'other text'`, is the same on both sides: `f` is called once.

## Why a user would hit this

A program has a user function with an effect of its own (it makes the next number, or writes a log), and a statement carries a comment or a string that names `PRAGMA busy_timeout`, or reads `pragma_busy_timeout`. The effect then happens two or three times. It is rare.

## Suspected area

By the code, in `crates/ox-rusqlite/src/lib.rs`: `BusyUse::of` searches the text of the statement for `pragma` and `busy_timeout`, anywhere. For such a statement `Statement::step_waiting` takes the first row, then resets the statement and runs it again in `Connection::showing_timeout`, which runs it once more when there is a busy handler.

`Statement::step_code` also does not use `step_write` for a write with such a text. So when its commit has to wait for a reader, it is rolled back and run again (case 3).

Related: #94 (closed) was about the trace and the authorizer seeing the second run; they no longer do, but the statement is still run twice. #56 (closed) was about writes that are run again while they wait; case 3 is a write its fix does not reach.
