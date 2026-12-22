**Likelihood:** Feature 2 × Data 3 × Defaults 3 = 18 (`likelihood:high`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `3678198d6f95468d56f765f6e82b975b8bd65e99`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: looked for timing effects (both runs of each engine agree, five control cases are the same), a probe mistake, a version or VFS mismatch, a documented limit in the README and docs/ox-rusqlite.md, and a duplicate among the open issues (#27, #30, #44); checked the cause against `retrying` in the source
**Bug hunter:** OxHunter

## Minimal reproduction

The database uses the default rollback journal. A write outside an explicit transaction waits, at its commit, for a reader on another connection. SQLite keeps the finished statement and waits. ox-rusqlite rolls it back and runs the whole statement again, until the reader is gone.

`rusqlite` is rusqlite 0.44 (features `functions`, `hooks`) for the expected output and `ox-rusqlite` (under the same name) for the actual one. Run it with `cargo run --release` in an empty directory. Only case 2 changes the busy timeout; the others keep the default of 5 seconds.

```rust
use rusqlite::functions::FunctionFlags;
use rusqlite::hooks::Action;
use rusqlite::{Connection, Result};
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::{sync::Arc, thread, time::Duration};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn count(c: &Connection) -> Result<i64> {
    c.query_row("SELECT count(*) FROM t", [], |r| r.get(0))
}

fn main() -> Result<()> {
    // 1. INSERT ... RETURNING while another connection reads for 400 ms
    let reader = Connection::open("1.db")?;
    reader.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x)")?;
    let writer = Connection::open("1.db")?;
    reader.execute_batch("BEGIN; SELECT count(*) FROM t")?;
    let h = thread::spawn(move || -> Result<Vec<i64>> {
        let mut s = writer.prepare("INSERT INTO t(x) VALUES ('p'),('q') RETURNING id")?;
        let ids: Result<Vec<i64>> = s.query_map([], |r| r.get(0))?.collect();
        ids
    });
    thread::sleep(ms(400));
    reader.execute_batch("COMMIT")?;
    let ids = h.join().unwrap()?;
    println!("1. each_row_returned_once={} table_rows={}", ids.len() == 2, count(&reader)?);

    // 2. the reader stays, and the writer's busy timeout is 100 ms
    let reader = Connection::open("2.db")?;
    reader.execute_batch("CREATE TABLE t(x)")?;
    let writer = Connection::open("2.db")?;
    writer.busy_timeout(ms(100))?;
    reader.execute_batch("BEGIN; SELECT count(*) FROM t")?;
    let mut s = writer.prepare("INSERT INTO t(x) VALUES ('r') RETURNING x")?;
    let (mut rows, mut errors) = (0, Vec::new());
    // `take` is only a bound for this test
    for r in s.query_map([], |r| r.get::<_, String>(0))?.take(500) {
        match r {
            Ok(_) => rows += 1,
            Err(e) => errors.push(e.sqlite_error_code()),
        }
    }
    println!("2. rows={rows} errors={errors:?}");

    // 3. a plain execute() with a user function and hooks
    let reader = Connection::open("3.db")?;
    reader.execute_batch("CREATE TABLE t(x)")?;
    let mut writer = Connection::open("3.db")?;
    let (f, u, r) = (Arc::new(AtomicI64::new(0)), Arc::new(AtomicI64::new(0)), Arc::new(AtomicI64::new(0)));
    let (f1, u1, r1) = (f.clone(), u.clone(), r.clone());
    writer.create_scalar_function("next_id", 0, FunctionFlags::SQLITE_UTF8, move |_| {
        Ok(f1.fetch_add(1, SeqCst) + 1)
    })?;
    writer.update_hook(Some(move |_: Action, _: &str, _: &str, _: i64| {
        u1.fetch_add(1, SeqCst);
    }))?;
    writer.rollback_hook(Some(move || {
        r1.fetch_add(1, SeqCst);
    }))?;
    reader.execute_batch("BEGIN; SELECT count(*) FROM t")?;
    let h = thread::spawn(move || writer.execute("INSERT INTO t VALUES (next_id())", []));
    thread::sleep(ms(400));
    reader.execute_batch("COMMIT")?;
    let n = h.join().unwrap()?;
    let stored: bool = reader.query_row("SELECT count(*) = 1 AND min(x) = 1 FROM t", [], |r| r.get(0))?;
    println!(
        "3. insert={n} stored_one_row_of_1={stored} function_once={} update_hook_once={} rollback_hook_never={}",
        f.load(SeqCst) == 1, u.load(SeqCst) == 1, r.load(SeqCst) == 0
    );

    // 4. a second reader arrives while the writer waits for the first one
    let r1 = Connection::open("4.db")?;
    r1.execute_batch("CREATE TABLE t(x)")?;
    let w = Connection::open("4.db")?;
    let r2 = Connection::open("4.db")?;
    r1.execute_batch("BEGIN; SELECT count(*) FROM t")?;
    let hw = thread::spawn(move || w.execute("INSERT INTO t VALUES (1)", []));
    thread::sleep(ms(500));
    let h2 = thread::spawn(move || -> Result<(Connection, i64)> {
        r2.execute_batch("BEGIN")?;
        let n = count(&r2)?;
        Ok((r2, n)) // its read transaction stays open
    });
    thread::sleep(ms(500));
    r1.execute_batch("COMMIT")?;
    let write = hw.join().unwrap();
    let (r2, saw) = h2.join().unwrap()?;
    drop(r2);
    println!("4. write={write:?} second_reader_saw={saw} rows_after={}", count(&r1)?);
    Ok(())
}
```

Kept as `checks/6-variant-hunt-2/repro/waiting-write-is-run-again.sh`.

## Expected (original SQLite)

The value of the original in each CI row (case, value), in the order of the program's cases 1 to 4:

```
returning_waits_for_reader	each_row_returned_once=true table_rows=2
returning_busy_timeout_reader_stays	rows=1 errors=["err(DatabaseBusy,5)"]
autocommit_write_waits_for_reader_runs_once	insert=1 stored_one_row_of_1=true function_once=true update_hook_once=true rollback_hook_never=true
writer_not_starved_by_new_reader	write=1 second_reader_saw=1 rows_after=1
```

## Actual (ox-sqlite)

```
returning_waits_for_reader	each_row_returned_once=false table_rows=2
returning_busy_timeout_reader_stays	rows=500 errors=[]
autocommit_write_waits_for_reader_runs_once	insert=1 stored_one_row_of_1=false function_once=false update_hook_once=false rollback_hook_never=false
writer_not_starved_by_new_reader	write=err(DatabaseBusy,5) second_reader_saw=0 rows_after=0
```

- Case 1: the caller does not get exactly the two rows that were inserted, and there is no error.
- Case 2: the busy timeout never ends the statement. One inserted row came back 500 times, and it stopped there only because the test stops at 500.
- Case 3: a plain `execute` calls the user function and the hooks more than once, and stores a wrong value (not 1).
- Case 4: a new reader gets in while the writer waits, so the insert fails after 5 seconds. In SQLite the new reader waits for the writer and sees its row.

The control cases are the same on both sides: the same writes with no reader, the same `execute` as in case 3 inside `BEGIN` ... `COMMIT`, and a writer that waits for one reader only.

## Why a user would hit this

A program with a connection pool or several threads, on the default journal mode, inserts while another connection reads. `INSERT ... RETURNING` for a batch of rows can then give the ids several times. A function that makes ids or counts is called too often. With readers that overlap, a write can fail with `SQLITE_BUSY` although SQLite would let it through.

## Suspected area

By the code, not run: `Connection::retrying` in `crates/ox-rusqlite/src/lib.rs`. The library's busy handler there never waits. It answers "do not wait", the step returns `SQLITE_BUSY`, and `retrying` sleeps and calls `sqlite3_step` again. But when the commit of a write outside a transaction gets `SQLITE_BUSY`, `sqlite3VdbeHalt` (`src/vdbeaux.c`) rolls the statement back. The next `sqlite3_step` resets it and runs it from the start. The rollback also gives up the PENDING lock (`unixLock` in `src/os_unix.c`) that keeps new readers out while a writer waits. With `RETURNING`, each new run returns a row before it reaches the commit, so the time already waited is forgotten.

Related, but not the same: #44 is about a commit made by a reset, which is not tried again, so the row is lost. This report is about a commit made in a step, which is tried again by running the whole statement again. #44 lists `execute` as not affected; case 3 shows that `execute` is affected in this other way.
