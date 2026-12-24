//! Statements that meet a lock another connection of the file holds.
use crate::util::*;
use rusqlite::functions::{Context, FunctionFlags};
use rusqlite::{Connection, Result, StatementStatus};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

const INSERT: &str = "INSERT INTO t(x) VALUES('n')";
const RETURNING: &str = "INSERT INTO t(x) VALUES('n') RETURNING id";

/// Whether `c` is in autocommit mode, and the rows another connection sees.
fn state(c: &Connection, db: &str) -> Result<String> {
    Ok(format!(
        "autocommit={} rows={}",
        c.is_autocommit(),
        count(&open(db)?)
    ))
}

/// Another connection that holds the file's exclusive lock.
fn exclusive(db: &str) -> Result<Connection> {
    let a = open(db)?;
    a.execute_batch("BEGIN EXCLUSIVE")?;
    Ok(a)
}

/// A statement of about two million rows that fills a small cache while a
/// reader holds the file; f() (row 5000) tells a thread, which interrupts
/// the connection 50 ms later.
fn interrupted_insert(db: &str, reader: bool, begin: bool) -> Result<String> {
    let c = create(db)?;
    c.execute_batch("PRAGMA synchronous=OFF; PRAGMA cache_size=10")?;
    c.busy_timeout(ms(0))?;
    let a = if reader { Some(reading(db)?) } else { None };
    let called = counting_function(&c)?;
    let h = c.get_interrupt_handle();
    let t = thread::spawn(move || {
        let start = Instant::now();
        while get(&called) == 0 && start.elapsed() < ms(15_000) {
            thread::sleep(ms(1));
        }
        thread::sleep(ms(50));
        h.interrupt();
    });
    if begin {
        c.execute_batch("BEGIN")?;
    }
    let r = val(c.execute(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2000000)
         INSERT INTO t(x) SELECT CASE WHEN i=5000 THEN f() ELSE zeroblob(40) END FROM n",
        [],
    ));
    joined(t);
    let s = format!("{r} autocommit={}", c.is_autocommit());
    drop(a);
    Ok(format!("{s} rows={}", count(&open(db)?)))
}

/// Runs `sql` as a statement whose rows are never reset, only finalized.
fn finalize_leaked(c: &Connection, sql: &str) -> Result<String> {
    let mut st = c.prepare(sql)?;
    let mut rows = st.query([])?;
    let id = match rows.next()? {
        Some(r) => r.get::<_, i64>(0)?,
        None => -1,
    };
    std::mem::forget(rows);
    Ok(format!("id={id} finalize={}", val(st.finalize())))
}

/// Two RETURNING statements of one connection, ended one after the other.
fn two_returning(c: &Connection, db: &str) -> Result<String> {
    let mut one = c.prepare(RETURNING)?;
    let mut two = c.prepare(RETURNING)?;
    let mut rows1 = one.query([])?;
    let a: i64 = rows1.next()?.map_or(Ok(-1), |r| r.get(0))?;
    let mut rows2 = two.query([])?;
    let b: i64 = rows2.next()?.map_or(Ok(-1), |r| r.get(0))?;
    drop(rows1);
    let first = c.is_autocommit();
    drop(rows2);
    Ok(format!(
        "ids={a},{b} after_first={first} then {}",
        state(c, db)?
    ))
}

/// The steps of the virtual machine and the calls of a progress handler, for
/// an INSERT that does not wait and for one that does.
fn steps_waiting(db: &str, writer: bool) -> Result<String> {
    let mut c = create(db)?;
    let calls = counter();
    let calls1 = calls.clone();
    c.progress_handler(
        1,
        Some(move || {
            add(&calls1);
            false
        }),
    )?;
    let mut st = c.prepare(INSERT)?;
    st.execute([])?;
    let free = (get(&calls), st.reset_status(StatementStatus::VmStep));
    let a = if writer {
        let a = open(db)?;
        a.execute_batch("BEGIN IMMEDIATE")?;
        a
    } else {
        reading(db)?
    };
    let h = later(a, 200, "COMMIT");
    let r = val(st.execute([]));
    joined(h)?;
    let waited = (
        get(&calls) - free.0,
        st.reset_status(StatementStatus::VmStep),
    );
    Ok(format!(
        "{r} steps_same={} progress_calls_same={}",
        waited.1 == free.1,
        waited.0 == free.0
    ))
}

/// How long a refused statement waited, as "about its timeout of 300 ms".
fn waited(c: &Connection, sql: &str) -> String {
    let t = Instant::now();
    let r = val(c.execute_batch(sql));
    let e = t.elapsed();
    format!("{r} in_time={}", e >= ms(250) && e < ms(3000))
}

pub fn case(name: &str, db: &str) -> Result<Option<String>> {
    Ok(Some(match name {
        // ---- a statement ended by finalize, not by reset
        "batch_returning_waits_for_reader" | "batch_returning_then_insert_waits_for_reader" => {
            let c = create(db)?;
            let h = later(reading(db)?, 200, "COMMIT");
            let mut sql = RETURNING.to_string();
            if name.contains("then_insert") {
                sql = format!("{sql}; {INSERT}");
            }
            let r = val(c.execute_batch(&sql));
            joined(h)?;
            format!("{r} {}", state(&c, db)?)
        }
        "batch_returning_refused" => {
            let c = create(db)?;
            c.busy_timeout(ms(0))?;
            let a = reading(db)?;
            let r = val(c.execute_batch(RETURNING));
            a.execute_batch("COMMIT")?;
            format!("{r} {}", state(&c, db)?)
        }
        "batch_returning_several_rows_waits_for_reader" => {
            let c = create(db)?;
            let h = later(reading(db)?, 200, "COMMIT");
            let r = val(c.execute_batch("UPDATE t SET x='z' RETURNING id"));
            joined(h)?;
            let z = int(&open(db)?, "SELECT count(*) FROM t WHERE x='z'");
            format!("{r} changed={}", val(z))
        }
        "finalize_leaked_returning_waits_for_reader" => {
            let c = create(db)?;
            let h = later(reading(db)?, 200, "COMMIT");
            let r = finalize_leaked(&c, RETURNING)?;
            joined(h)?;
            format!("{r} {}", state(&c, db)?)
        }
        "finalize_leaked_returning_refused" => {
            let c = create(db)?;
            c.busy_timeout(ms(0))?;
            let a = reading(db)?;
            let r = finalize_leaked(&c, RETURNING)?;
            a.execute_batch("COMMIT")?;
            format!("{r} {}", state(&c, db)?)
        }
        "two_returning_wait_for_reader" => {
            let c = create(db)?;
            let h = later(reading(db)?, 200, "COMMIT");
            let r = two_returning(&c, db)?;
            joined(h)?;
            r
        }
        "two_returning_refused" => {
            let c = create(db)?;
            c.busy_timeout(ms(0))?;
            let _a = reading(db)?;
            two_returning(&c, db)?
        }
        // ---- the pragmas that run a statement more than once
        "checkpoint_pragma_events" | "checkpoint_pragma_events_waiting" => {
            let mut c = create(db)?;
            c.execute_batch("PRAGMA journal_mode=WAL")?;
            let a = reading(db)?;
            c.execute(INSERT, [])?;
            let h = if name.ends_with("waiting") {
                Some(later(a, 200, "COMMIT"))
            } else {
                a.execute_batch("COMMIT")?;
                None
            };
            let l = traced_rows(&mut c)?;
            let r = val(int(&c, "PRAGMA wal_checkpoint(TRUNCATE)"));
            if let Some(h) = h {
                joined(h)?;
            }
            format!(
                "busy={r} stmt={} row={} profile={}",
                entries(&l, "stmt"),
                entries(&l, "row"),
                entries(&l, "profile")
            )
        }
        "checkpoint_pragma_status_run" => {
            let c = create(db)?;
            c.execute_batch("PRAGMA journal_mode=WAL")?;
            c.execute(INSERT, [])?;
            let mut st = c.prepare("PRAGMA wal_checkpoint")?;
            let r = val(st.query_row([], |r| r.get::<_, i64>(0)));
            format!("busy={r} run={}", st.get_status(StatementStatus::Run))
        }
        "busy_timeout_pragma_events" => {
            let mut c = create(db)?;
            let l = traced_rows(&mut c)?;
            let mut st = c.prepare("PRAGMA busy_timeout")?;
            let r = val(st.query_row([], |r| r.get::<_, i64>(0)));
            let run = st.get_status(StatementStatus::Run);
            drop(st);
            format!("{r} run={run} {}", take(&l))
        }
        "busy_timeout_text_calls_function" | "busy_timeout_text_calls_function_with_handler" => {
            let mut c = create(db)?;
            if name.ends_with("handler") {
                c.busy_handler(Some(|_: i32| false))?;
            }
            let n = counting_function(&c)?;
            let mut out = String::new();
            for sql in [
                "SELECT f() FROM pragma_busy_timeout",
                "SELECT f(), 'pragma busy_timeout'",
                "SELECT f(), 'pragma wal_checkpoint'",
                "SELECT f() -- PRAGMA busy_timeout",
                "SELECT f() AS busy_timeout",
                "SELECT f()",
            ] {
                let before = get(&n);
                let r = val(int(&c, sql));
                out += &format!("{r}:calls={} ", get(&n) - before);
            }
            out
        }
        "create_table_as_with_busy_timeout_text_waits_for_reader" => {
            let c = create(db)?;
            let n = counting_function(&c)?;
            let h = later(reading(db)?, 200, "COMMIT");
            let r = val(c.execute_batch("CREATE TABLE u AS SELECT f() a, 'pragma busy_timeout' b"));
            joined(h)?;
            let rows = val(int(&open(db)?, "SELECT count(*) FROM u"));
            format!("{r} f_called_once={} rows={rows}", get(&n) == 1)
        }
        "create_table_as_waits_for_reader" => {
            let c = create(db)?;
            let n = counting_function(&c)?;
            let h = later(reading(db)?, 200, "COMMIT");
            let r = val(c.execute_batch("CREATE TABLE u AS SELECT f() a, 'other text' b"));
            joined(h)?;
            let rows = val(int(&open(db)?, "SELECT count(*) FROM u"));
            format!("{r} f_called_once={} rows={rows}", get(&n) == 1)
        }
        // ---- a cache that spills while a reader holds the file
        "interrupt_after_spill" => interrupted_insert(db, true, false)?,
        "interrupt_after_spill_in_transaction" => interrupted_insert(db, true, true)?,
        "control_interrupt_long_insert" => interrupted_insert(db, false, false)?,
        "spill_in_transaction_calls_handler" => {
            let mut c = create(db)?;
            c.execute_batch("PRAGMA cache_size=10")?;
            let _a = reading(db)?;
            let l = log();
            let l1 = l.clone();
            c.busy_handler(Some(move |n: i32| {
                push(&l1, n.to_string());
                n < 2
            }))?;
            c.execute_batch("BEGIN")?;
            let sql = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<3000)
                       INSERT INTO t(x) SELECT zeroblob(500) FROM n";
            let r = val(c.execute(sql, []));
            let first = take(&l);
            let r2 = val(c.execute(sql, []));
            let second = take(&l);
            let r3 = val(c.execute_batch("COMMIT"));
            format!("{r} {first} {r2} {second} commit={r3} {}", take(&l))
        }
        // ---- what a wait must not change
        "steps_waiting_for_writer" => steps_waiting(db, true)?,
        "steps_waiting_for_reader" => steps_waiting(db, false)?,
        "rowid_after_refused_writes" => {
            let c = create(db)?;
            c.busy_timeout(ms(0))?;
            let a = reading(db)?;
            let mut out = String::new();
            let mut one = |what: &str, r: String| {
                out += &format!(
                    "{what}={r} rowid={} changes={} total={} ",
                    c.last_insert_rowid(),
                    c.changes(),
                    c.total_changes()
                );
            };
            one("start", String::new());
            one("insert", val(c.execute(INSERT, [])));
            let r = c.query_row(RETURNING, [], |r| r.get::<_, i64>(0));
            one("returning", val(r));
            one("update", val(c.execute("UPDATE t SET x=x", [])));
            one(
                "begin",
                val(c.execute_batch("BEGIN; INSERT INTO t VALUES(9,9)")),
            );
            one("commit", val(c.execute_batch("COMMIT")));
            one("rollback", val(c.execute_batch("ROLLBACK")));
            a.execute_batch("COMMIT")?;
            one("insert", val(c.execute(INSERT, [])));
            out
        }
        "interrupt_from_busy_handler" | "interrupt_from_busy_handler_commit" => {
            let mut c = create(db)?;
            let a = open(db)?;
            if name.ends_with("commit") {
                a.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            } else {
                a.execute_batch("BEGIN IMMEDIATE")?;
            }
            let h = c.get_interrupt_handle();
            let calls = counter();
            let calls1 = calls.clone();
            c.busy_handler(Some(move |n: i32| {
                add(&calls1);
                if n == 0 {
                    h.interrupt();
                }
                n < 4
            }))?;
            let r = val(c.execute(INSERT, []));
            a.execute_batch("COMMIT")?;
            let next = val(c.execute(INSERT, []));
            format!("{r} calls={} next={next}", get(&calls))
        }
        "function_writes_other_file_while_waiting" => {
            let c = create(db)?;
            let other = create(&format!("{db}2"))?;
            let other = Arc::new(Mutex::new(other));
            let other1 = other.clone();
            c.create_scalar_function(
                "g",
                0,
                FunctionFlags::SQLITE_UTF8,
                move |_: &mut Context<'_>| -> Result<i64> {
                    let o = other1.lock().unwrap();
                    o.execute(INSERT, [])?;
                    Ok(o.last_insert_rowid())
                },
            )?;
            let h = later(reading(db)?, 200, "COMMIT");
            let r = val(c.execute("INSERT INTO t(x) VALUES(g())", []));
            joined(h)?;
            let x = val(int(&c, "SELECT x FROM t WHERE id=4"));
            let o = count(&other.lock().unwrap());
            format!("{r} x={x} rows={} other_rows={o}", count(&c))
        }
        "busy_timeout_lengths" => {
            let c = create(db)?;
            c.busy_timeout(ms(300))?;
            let a = open(db)?;
            a.execute_batch("BEGIN IMMEDIATE")?;
            let insert = waited(&c, INSERT);
            let begin = waited(&c, "BEGIN IMMEDIATE");
            a.execute_batch("COMMIT; BEGIN; SELECT count(*) FROM t")?;
            let autocommit = waited(&c, INSERT);
            let excl = waited(&c, "BEGIN EXCLUSIVE");
            c.execute_batch("BEGIN; INSERT INTO t(x) VALUES('m')")?;
            let commit = waited(&c, "COMMIT");
            c.execute_batch("ROLLBACK")?;
            format!(
                "insert:{insert} immediate:{begin} autocommit:{autocommit} exclusive:{excl} commit:{commit}"
            )
        }
        // ---- a prepare that waits for the schema
        "authorizer_table_info_waiting" | "authorizer_select_waiting" => {
            create(db)?;
            let a = exclusive(db)?;
            let mut c = open(db)?;
            let l = authorized(&mut c, false)?;
            let h = later(a, 200, "COMMIT");
            let sql = if name.contains("table_info") {
                "PRAGMA table_info(t)"
            } else {
                "SELECT id FROM t"
            };
            let r = val(int(&c, sql));
            joined(h)?;
            // (what is asked is timing-free; how often must be once each)
            format!("{r} {}", take(&l))
        }
        "authorizer_table_info_no_wait" => {
            create(db)?;
            let mut c = open(db)?;
            let l = authorized(&mut c, false)?;
            let r = val(int(&c, "PRAGMA table_info(t)"));
            format!("{r} {}", take(&l))
        }
        "table_info_refused" => {
            create(db)?;
            let _a = exclusive(db)?;
            let mut c = open(db)?;
            c.busy_timeout(ms(0))?;
            let l = authorized(&mut c, false)?;
            let r = val(int(&c, "PRAGMA table_info(t)"));
            format!("{r} {}", take(&l))
        }
        _ => return Ok(None),
    }))
}
