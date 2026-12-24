**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 1 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (it compared the quoted lines with the CI output, checked the transactions and timeouts of the probe, looked for a sentence about the late close in the README, the documents and the changelog and for an older issue for the same thing, and read the code; it did not run anything again. The bug stood)

## Minimal reproduction

A connection reads the file in a transaction. A callback of another connection's `INSERT` drops it. In SQLite this ends its read lock at once, and the `INSERT` commits. In ox-rusqlite the dropped connection keeps its lock until the `INSERT` is over, so the commit is refused and the row is not stored. The busy timeout is set to 0 (the default is 5 seconds), and the database uses the default rollback journal.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
let c = Connection::open("a.db")?; // t(id INTEGER PRIMARY KEY, x) with 3 rows
c.busy_timeout(Duration::ZERO)?;
let r = Connection::open("a.db")?;
r.execute_batch("BEGIN")?;
r.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
let reader = Mutex::new(Some(r));
c.create_scalar_function("f", 0, FunctionFlags::SQLITE_UTF8, move |_| {
    drop(reader.lock().unwrap().take());
    Ok(7)
})?;
c.execute_batch("INSERT INTO t(x) VALUES(f())")?; // Ok?
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

| Case | What is different |
| --- | --- |
| `drop_reader_in_update_hook` | the update hook drops the connection |
| `drop_reader_in_apply_filter` | the table filter of `Connection::apply` drops it; the changeset has two inserts |
| `drop_reader_in_function_wait` | as the first, but with a busy handler that writes down its calls |

Kept as `checks/6-variant-hunt-5/repro/connection-dropped-in-callback-keeps-lock.sh`; it runs the case `drop_reader_in_function` and the three cases above of the check's probe.

## Expected (original SQLite)

Each line is a case and its value: the result of the write, in brackets the calls of the busy handler (not in the `apply` case), and the number of rows afterwards.

```
drop_reader_in_function	ok [] autocommit=true rows=4
drop_reader_in_update_hook	ok [] autocommit=true rows=4
drop_reader_in_apply_filter	ok rows=5
drop_reader_in_function_wait	ok [] autocommit=true rows=4
```

## Actual (ox-sqlite)

```
drop_reader_in_function	err(DatabaseBusy,5) [] autocommit=true rows=3
drop_reader_in_update_hook	err(DatabaseBusy,5) [] autocommit=true rows=3
drop_reader_in_apply_filter	err(DatabaseBusy,5) rows=3
drop_reader_in_function_wait	ok [0] autocommit=true rows=4
```

With a busy handler that waits, the write succeeds on both sides, but the handler is called once where SQLite does not call it. By the code, the default timeout of 5 seconds hides the difference in the same way. So the error is seen only with a timeout of 0, or with a handler that says no.

The same three cases with the writer having the file attached (`drop_far_reader_in_function` and others) are not among the cases that differ.

"Differences from rusqlite" in `docs/ox-rusqlite.md` says that a callback must not wait for another thread that uses the same file. It does not say that a connection closed in a callback stays open for a while.

## Why a user would hit this

A program keeps its connections in a pool or a cache, and a function or hook removes one that is not needed any more. If that one was still reading, a write that SQLite does is refused with "database is locked", although the connection that stood in the way is gone for the program.

## Suspected area

By the code, not run: `Drop` of the connection in `crates/ox-rusqlite/src/lib.rs`. If the thread is in a call of the same library instance, the connection is only put on the list `put_off`. `LibraryGuard::close_put_off` closes it when that call ends. The commit of the running write is inside the call, so the reader's lock is still there.

Related, but not the same: #135 (closed). There, such a drop stopped every connection to the file. Closing the connection later avoids that; what is reported here is what the delay does to the write that runs.
