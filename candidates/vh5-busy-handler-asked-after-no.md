**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 1 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared both lines below with the CI results of two runs, followed the extra call through the code, read SQLite's documentation of the busy handler, and checked whether #113 (callbacks that can run more than once) already accepts it. The bug stood.

## Minimal reproduction

A program sets its own busy handler, which gives up at its third call. SQLite then ends the statement with `SQLITE_BUSY`. ox-rusqlite calls the handler once more, with the same number, before it gives the error. This happens when the statement reads a file that a connection of another library instance waits to write.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// a.db has the table t with 3 rows, rollback journal
let mut w = Connection::open("a.db")?;
let mut y = Connection::open("c.db")?;
y.execute_batch("ATTACH 'a.db' AS b")?;
y.query_row("SELECT count(*) FROM b.t", [], |r| r.get::<_, i64>(0))?;
y.busy_handler(Some(|n| { println!("{n}"); n < 2 }))?;

let reader = Connection::open("a.db")?;
reader.execute_batch("BEGIN; SELECT count(*) FROM t")?;

// w has to wait at its COMMIT. The first time its handler is asked, y reads:
//     y.query_row("SELECT count(*) FROM b.t", ..)      // prints 0 1 2 ?
// the second time, reader ends with COMMIT
w.execute_batch("BEGIN; INSERT INTO t(x) VALUES('w'); COMMIT")?;
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

With an `INSERT` in place of the `SELECT` of `y` (`handler_again_after_no_insert`) both sides are the same.

Kept as `checks/6-variant-hunt-5/repro/busy-handler-asked-after-no.sh`; it runs the case `handler_again_after_no` of the check's probe.

## Expected (original SQLite)

In brackets: the numbers `y`'s handler was called with, the result of `y`'s `SELECT`, and the result of `reader`'s `COMMIT`. Then the result of `w` and the number of rows.

```
handler_again_after_no	[0 1 2 err(DatabaseBusy,5) ok] ok rows=4
```

## Actual (ox-sqlite)

```
handler_again_after_no	[0 1 2 2 err(DatabaseBusy,5) ok] ok rows=4
```

The handler said no at 2 and is asked with 2 again. Only this extra call differs: the statement's result and its error are the same on both sides.

SQLite's documentation of `sqlite3_busy_handler` says: "If the busy callback returns 0, then no additional attempts are made to access the database and SQLITE_BUSY is returned to the application."

This is not in the list of callbacks that can run more than once in `docs/ox-rusqlite.md` (a virtual table's `sync`, the authorizer, the progress handler, and the row event of a trace).

## Why a user would hit this

A busy handler asks the user "try again?" or writes a line to a log when it gives up. It does so twice for one statement. By the code, if it answers yes the second time, the wait goes on although it had been ended (not run).

## Suspected area

By the code, not run: `Connection::let_writers` and `Connection::retrying_from` in `crates/ox-rusqlite/src/lib.rs`. Before a query starts, `let_writers` waits while a writer of another instance waits for the file, and asks the handler for that. If the handler says no, the query is started all the same. It meets the writer's lock, and `retrying_from` asks the handler again with the count it had.

`let_writers` was added for #133 (closed), so this is newer than 0.2.16.
