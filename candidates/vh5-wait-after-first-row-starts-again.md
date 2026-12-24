**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (it compared the quoted lines with the CI output, looked for a result that changes between runs, different SQLite versions, mistakes in the probe, a documented limit and an older issue for the same thing, and read the code; it did not run anything again. The bug stood)

## Minimal reproduction

A `SELECT` over `a.db` asks, row by row, for something of the attached file `b.db`. Row 1 does not need `b.db`. Row 2 does, and another connection has `b.db` locked for a moment. SQLite waits there and goes on with row 2. ox-rusqlite waits too, but then starts the statement again: the program gets row 1 a second time, without an error. Both files use the default rollback journal.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
let mut c = Connection::open("a.db")?;  // t(id INTEGER PRIMARY KEY, x) with 3 rows
let holder = Connection::open("b.db")?; // the same table
c.execute_batch("ATTACH 'b.db' AS b")?;
c.query_row("SELECT count(*) FROM b.t", [], |r| r.get::<_, i64>(0))?;
holder.execute_batch("BEGIN EXCLUSIVE")?;
c.busy_handler(Some(move |n: i32| {
    holder.execute_batch("ROLLBACK").unwrap(); // the lock is free after the first wait
    n < 3
}))?;
let mut stmt = c.prepare(
    "SELECT id, (SELECT page_count>0 FROM pragma_page_count(
        CASE WHEN t.id>1 THEN 'b' ELSE 'main' END)) FROM t ORDER BY id")?;
let mut rows = stmt.query([])?;
while let Some(row) = rows.next()? {
    println!("{}", row.get::<_, i64>(0)?); // 1 2 3?
}
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

The other cases use the same subquery, below `PAGES`. `f()` returns the number of its call.

| Case | What it runs |
| --- | --- |
| `mid_rows_in_transaction` | the same `SELECT` after `BEGIN; INSERT INTO t(x) VALUES('d')` |
| `mid_rows_with_function` | `SELECT f(), PAGES FROM t ORDER BY id` |
| `mid_insert_select` | `INSERT INTO t(x) SELECT f()\|\|'-'\|\|PAGES FROM t ORDER BY id` |
| `mid_insert_select_in_transaction` | the same after `BEGIN` |
| `mid_update` | `UPDATE t SET x=f()\|\|'-'\|\|PAGES` |
| `mid_create_table_as` | `CREATE TABLE n AS SELECT f() AS v, PAGES FROM t` |

Kept as `checks/6-variant-hunt-5/repro/wait-after-first-row-starts-again.sh`; it runs the case `mid_rows` and the six cases above of the check's probe.

## Expected (original SQLite)

Each line is a case and its value. First the result: for a query its rows, first column and second column. Then in brackets, in order, the calls of `f()`, of the busy handler (`wait 0 ok`: its first call, which frees the lock) and of the update hook. At the end what is in `t`.

```
mid_rows	1:Integer(1) 2:Integer(1) 3:Integer(1) [wait 0 ok] autocommit changes=3 [1=a 2=b 3=c]
mid_rows_in_transaction	1:Integer(1) 2:Integer(1) 3:Integer(1) 4:Integer(1) [update 4 wait 0 ok] ok changes=4 [1=a 2=b 3=c 4=d]
mid_rows_with_function	1:Integer(1) 2:Integer(1) 3:Integer(1) [f f wait 0 ok f] autocommit changes=3 [1=a 2=b 3=c]
mid_insert_select	3 [f f wait 0 ok f update 4 update 5 update 6] autocommit changes=6 [1=a 2=b 3=c 4=1-1 5=2-1 6=3-1]
mid_insert_select_in_transaction	3 [f f wait 0 ok f update 4 update 5 update 6] ok changes=6 [1=a 2=b 3=c 4=1-1 5=2-1 6=3-1]
mid_update	3 [f update 1 f wait 0 ok update 2 f update 3] autocommit changes=6 [1=1-1 2=2-1 3=3-1]
mid_create_table_as	ok [f f wait 0 ok f] autocommit changes=3 [1=a 2=b 3=c]
```

## Actual (ox-sqlite)

```
mid_rows	1:Integer(1) 1:Integer(1) 2:Integer(1) 3:Integer(1) [wait 0 ok] autocommit changes=3 [1=a 2=b 3=c]
mid_rows_in_transaction	1:Integer(1) 1:Integer(1) 2:Integer(1) 3:Integer(1) 4:Integer(1) [update 4 wait 0 ok] ok changes=4 [1=a 2=b 3=c 4=d]
mid_rows_with_function	1:Integer(1) 3:Integer(1) 4:Integer(1) 5:Integer(1) [f f wait 0 ok f f f] autocommit changes=3 [1=a 2=b 3=c]
mid_insert_select	3 [f f wait 0 ok f f f update 4 update 5 update 6] autocommit changes=6 [1=a 2=b 3=c 4=3-1 5=4-1 6=5-1]
mid_insert_select_in_transaction	3 [f f wait 0 ok f f f update 4 update 5 update 6] ok changes=6 [1=a 2=b 3=c 4=3-1 5=4-1 6=5-1]
mid_update	3 [f update 1 f wait 0 ok f update 1 f update 2 f update 3] autocommit changes=6 [1=3-1 2=4-1 3=5-1]
mid_create_table_as	ok [f f wait 0 ok f f f] autocommit changes=3 [1=a 2=b 3=c]
```

- `mid_rows` and `mid_rows_in_transaction`: row 1 comes twice, so three rows are read as four (and four as five).
- `mid_rows_with_function`: the first row is from the first run, the others from the second.
- `mid_insert_select`, `mid_insert_select_in_transaction` and `mid_update`: the values of the second run are stored, `3-1 4-1 5-1` instead of `1-1 2-1 3-1`. In `mid_update` the update hook is told of row 1 twice.
- `mid_create_table_as`: `f()` is called five times instead of three. The case does not print what is in the new table.

This contradicts `docs/ox-rusqlite.md`, "Differences from rusqlite": "**A call that waits for a lock is made again after each wait**, where SQLite waits inside the one call. Its result is the same, but what comes before the lock is repeated, so some callbacks can run more than once". Here the result is not the same.

## Why a user would hit this

A program lists something for each attached database in one query, with a pragma's table such as `pragma_page_count`. Another connection commits to one of the files at that moment. By the code, the list then has the rows before that file twice, without an error, and a program that adds up the rows it reads gets too much. (An SQL `sum()` has to wait before its first row, so by the code it is not affected.) That query itself was not run; the cases use the same table of a pragma.

It needs a statement that asks for a lock only after it has begun. Most statements take the locks of all their databases before the first row, and then a second start is not seen. The cases show it for the table of a pragma whose database is known only at run time. A virtual table of the program's own that queries another file may do the same; that was not tested. The cases use a busy handler; none tests the default busy timeout of 5 seconds. By the code, with that timeout:

- a query starts again in the same way;
- a write starts again inside a transaction of the program, or when ox-rusqlite puts the write into a transaction of its own, for example because another connection of the same process has a lock on one of the files;
- any other write outside a transaction waits inside the one call, and nothing starts again.

## Suspected area

By the code, not run: `Connection::retrying_from` in `crates/ox-rusqlite/src/lib.rs`. The library's busy handler (`record_busy`) only notes the wish to wait and says no. The inner `PRAGMA` of the table's `xFilter` (`pragmaVtabFilter`, `src/pragma.c`) then fails with `SQLITE_BUSY`, and with it the whole statement. After the wait `retrying_from` makes the same `sqlite3_step` again. A step of a statement that has failed starts it from the beginning (`sqlite3Step`, `src/vdbeapi.c`). `retrying_start` and `step_in` do not look at whether the statement has already given a row.

Related, but not the same:

- #56, #97 and #129 (closed) were writes that ran twice because the wait was at their commit. Here the wait is in the middle, and queries are affected too.
- #113 (closed) is about callbacks that are called again while a statement waits for its first lock; the rows were right.
- #117 (closed) was a query run twice because of words in its text, without any lock.
