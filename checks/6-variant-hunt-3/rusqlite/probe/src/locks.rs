//! Waiting for locks, interrupts, the write's own transaction.
use crate::util::*;
use rusqlite::functions::FunctionFlags;
use rusqlite::hooks::{Action, AuthContext, Authorization};
use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::wal::CheckpointMode;
use rusqlite::{Connection, Result, StatementStatus};

type Op = fn(&Connection) -> String;

/// What the busy handler of `b` is called with (it gives up at 3) while
/// `op` meets the lock of `holder`, and `op` again once the lock is gone.
fn handler_calls(db: &str, wal: bool, before: &str, holder: &str, op: Op) -> Result<String> {
    let a = create(db)?;
    if wal {
        a.execute_batch("PRAGMA journal_mode=WAL; INSERT INTO t(x) VALUES('w')")?;
    }
    let mut b = open(db)?;
    int(&b, "SELECT count(*) FROM t")?;
    let l = log();
    let l1 = l.clone();
    b.busy_handler(Some(move |n: i32| {
        push(&l1, n.to_string());
        n < 3
    }))?;
    b.execute_batch(before)?;
    a.execute_batch(holder)?;
    let first = op(&b);
    let calls = take(&l);
    let auto = b.is_autocommit();
    a.execute_batch("COMMIT")?;
    let again = op(&b);
    Ok(format!(
        "first={first} calls={calls} autocommit={auto} again={again} calls={} rows={}",
        take(&l),
        count(&a)
    ))
}

fn batch(c: &Connection, sql: &str) -> String {
    val(c.execute_batch(sql))
}

const READ: &str = "BEGIN; SELECT count(*) FROM t";

pub fn handler_case(name: &str, db: &str) -> Result<Option<String>> {
    let h = |before: &str, holder: &str, op: Op| handler_calls(db, false, before, holder, op);
    let w = |before: &str, holder: &str, op: Op| handler_calls(db, true, before, holder, op);
    Ok(Some(match name {
        "begin_immediate" => h("", "BEGIN IMMEDIATE", |c| {
            let r = batch(c, "BEGIN IMMEDIATE");
            format!("{r} {}", if c.is_autocommit() { "none" } else { "begun" })
        })?,
        "insert" => h("", READ, |c| {
            val(c.execute("INSERT INTO t(x) VALUES('n')", []))
        })?,
        "insert_returning" => h("", READ, |c| {
            val(
                c.query_row("INSERT INTO t(x) VALUES('n') RETURNING id", [], |r| {
                    r.get::<_, i64>(0)
                }),
            )
        })?,
        "delete_no_match" => h(
            "",
            READ,
            |c| val(c.execute("DELETE FROM t WHERE id=99", [])),
        )?,
        "commit" => h("BEGIN; INSERT INTO t(x) VALUES('n')", READ, |c| {
            batch(c, "COMMIT")
        })?,
        "release_savepoint" => h("SAVEPOINT s; INSERT INTO t(x) VALUES('n')", READ, |c| {
            batch(c, "RELEASE s")
        })?,
        "select" => h("", "BEGIN EXCLUSIVE", |c| count(c))?,
        "read_then_write" => h(READ, "BEGIN IMMEDIATE", |c| {
            val(c.execute("INSERT INTO t(x) VALUES('n')", []))
        })?,
        "create_table" => h("", READ, |c| batch(c, "CREATE TABLE IF NOT EXISTS u(y)"))?,
        "drop_table" => h("CREATE TABLE u(y)", READ, |c| {
            batch(c, "DROP TABLE IF EXISTS u")
        })?,
        "user_version" => h("", READ, |c| {
            let r = batch(c, "PRAGMA user_version=7");
            format!("{r} {}", val(int(c, "PRAGMA user_version")))
        })?,
        "journal_mode" => h("", READ, |c| {
            val(c.query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0)))
        })?,
        "vacuum" => h("", READ, |c| batch(c, "VACUUM"))?,
        "temp_table" => h("CREATE TEMP TABLE m(y)", READ, |c| {
            val(c.execute("INSERT INTO m SELECT id FROM t", []))
        })?,
        "reindex" => h("CREATE INDEX i ON t(x)", READ, |c| batch(c, "REINDEX"))?,
        "blob_open" => h("", "BEGIN IMMEDIATE", |c| {
            val(c.blob_open("main", "t", "x", 1, false).map(|b| b.len()))
        })?,
        "blob_close" => h("", READ, |c| {
            match c.blob_open("main", "t", "x", 1, false) {
                Ok(mut b) => {
                    let w = val(b.write_at(b"Z", 0));
                    format!("{w} {}", val(b.close()))
                }
                Err(e) => err(&e),
            }
        })?,
        "wal_insert_with_reader" => w("", READ, |c| {
            val(c.execute("INSERT INTO t(x) VALUES('n')", []))
        })?,
        "wal_insert_with_writer" => w("", "BEGIN IMMEDIATE", |c| {
            val(c.execute("INSERT INTO t(x) VALUES('n')", []))
        })?,
        "wal_snapshot" => w(READ, "INSERT INTO t(x) VALUES('m'); BEGIN; SELECT 1", |c| {
            val(c.execute("INSERT INTO t(x) VALUES('n')", []))
        })?,
        "wal_checkpoint_passive" => w("", READ, |c| {
            val(c.wal_checkpoint_v2(Some("main"), CheckpointMode::PASSIVE))
        })?,
        "wal_checkpoint_truncate" => w("", READ, |c| {
            val(c.wal_checkpoint_v2(Some("main"), CheckpointMode::TRUNCATE))
        })?,
        "wal_checkpoint_pragma" => w("", READ, |c| {
            val(c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            }))
        })?,
        "wal_journal_mode" => w("", READ, |c| {
            val(c.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get::<_, String>(0)))
        })?,
        _ => return Ok(None),
    }))
}

/// `op` waits for `holder`'s lock (gone after 500 ms); it is interrupted
/// after 200 ms. Then the connection's state.
fn interrupted_wait(db: &str, before: &str, holder: &str, op: Op) -> Result<String> {
    let a = create(db)?;
    let b = open(db)?;
    int(&b, "SELECT count(*) FROM t")?;
    b.busy_timeout(ms(10_000))?;
    b.execute_batch(before)?;
    a.execute_batch(holder)?;
    let i = interrupt_later(&b, 200);
    let h = later(a, 500, "COMMIT");
    let r = op(&b);
    joined(i);
    let a = joined(h)?;
    let auto = b.is_autocommit();
    // (whatever is left open)
    let end = batch(&b, "ROLLBACK");
    Ok(format!(
        "{r} autocommit={auto} rollback={end} rows={}",
        count(&a)
    ))
}

/// A write that fails to commit: the counters after it.
fn failed_commit(db: &str, setup: &str, sql: &str, hook: Option<bool>, fk: bool) -> Result<String> {
    let a = create(db)?;
    a.execute_batch(setup)?;
    let mut b = open(db)?;
    if fk {
        b.execute_batch("PRAGMA foreign_keys=ON")?;
    }
    b.execute("INSERT INTO t(x) VALUES('one')", [])?;
    a.execute_batch(READ)?;
    b.busy_timeout(ms(0))?;
    if let Some(refuse) = hook {
        a.execute_batch("COMMIT; PRAGMA journal_mode=WAL; BEGIN; SELECT count(*) FROM t")?;
        b.commit_hook(Some(move || refuse))?;
    }
    let before = b.total_changes();
    let r = val(b.execute(sql, []));
    let (n, t) = (b.changes(), b.total_changes() - before);
    let id = b.last_insert_rowid();
    a.execute_batch("COMMIT")?;
    Ok(format!(
        "{r} changes={n} total=+{t} rowid={id} autocommit={} rows={}",
        b.is_autocommit(),
        count(&a)
    ))
}

/// Our own SELECT is open while a write of the same connection fails to
/// commit, another connection reading.
fn open_select_and_failed_write(db: &str, sql: &str) -> Result<String> {
    let a = create(db)?;
    let b = open(db)?;
    b.busy_timeout(ms(0))?;
    let mut s = b.prepare("SELECT id FROM t")?;
    let mut rows = s.query([])?;
    let mut ids = Vec::new();
    if let Some(r) = rows.next()? {
        ids.push(r.get::<_, i64>(0)?);
    }
    a.execute_batch(READ)?;
    let w = batch(&b, sql);
    let mut end = "end".to_string();
    loop {
        match rows.next() {
            Ok(Some(r)) => ids.push(r.get(0)?),
            Ok(None) => break,
            Err(e) => {
                end = err(&e);
                break;
            }
        }
    }
    drop(rows);
    a.execute_batch("COMMIT")?;
    let again = batch(&b, sql);
    Ok(format!("write={w} select={ids:?} {end} again={again}"))
}

/// The trace events of `sql` on a connection that waits 300 ms for
/// `holder`: whether there was one of each kind, as without waiting.
fn traced_wait(db: &str, holder: &str, sql: &str) -> Result<String> {
    let a = create(db)?;
    let mut b = open(db)?;
    int(&b, "SELECT count(*) FROM t")?;
    b.busy_timeout(ms(10_000))?;
    let l = traced(&mut b)?;
    a.execute_batch(holder)?;
    let h = later(a, 300, "COMMIT");
    let r = batch(&b, sql);
    joined(h)?;
    Ok(format!(
        "{r} one_stmt={} one_profile={}",
        entries(&l, "stmt") == 1,
        entries(&l, "profile") == 1
    ))
}

pub fn case(name: &str, db: &str) -> Result<Option<String>> {
    Ok(Some(match name {
        // ---- interrupts
        "interrupt_begin_immediate_wait" => {
            interrupted_wait(db, "", "BEGIN IMMEDIATE", |c| batch(c, "BEGIN IMMEDIATE"))?
        }
        "interrupt_commit_wait" => {
            interrupted_wait(db, "BEGIN; INSERT INTO t(x) VALUES('n')", READ, |c| {
                batch(c, "COMMIT")
            })?
        }
        "interrupt_insert_wait_for_writer" => interrupted_wait(db, "", "BEGIN IMMEDIATE", |c| {
            val(c.execute("INSERT INTO t(x) VALUES('n')", []))
        })?,
        "interrupt_insert_wait_for_reader" => interrupted_wait(db, "", READ, |c| {
            val(c.execute("INSERT INTO t(x) VALUES('n')", []))
        })?,
        "interrupt_pragma_read_wait" => interrupted_wait(db, "", "BEGIN EXCLUSIVE", |c| {
            val(int(c, "PRAGMA user_version"))
        })?,
        "interrupt_between_returning_rows" | "interrupt_between_returning_rows_in_transaction" => {
            let c = create(db)?;
            let explicit = name.ends_with("transaction");
            if explicit {
                c.execute_batch("BEGIN")?;
            }
            let i = c.get_interrupt_handle();
            let mut s = c.prepare("INSERT INTO t(x) VALUES('p'),('q') RETURNING id")?;
            let mut rows = s.query([])?;
            let first = val(rows.next().map(|r| r.is_some()));
            i.interrupt();
            let second = val(rows.next().map(|r| r.is_some()));
            drop(rows);
            drop(s);
            format!(
                "first={first} second={second} autocommit={} rows={}",
                c.is_autocommit(),
                count(&c)
            )
        }
        "interrupt_idle_then_checkpoint" => {
            let c = create(db)?;
            c.execute_batch("PRAGMA journal_mode=WAL; INSERT INTO t(x) VALUES('w')")?;
            c.get_interrupt_handle().interrupt();
            let one = val(c.wal_checkpoint_v2(Some("main"), CheckpointMode::PASSIVE));
            let two = val(c.wal_checkpoint_v2(Some("main"), CheckpointMode::PASSIVE));
            format!("first={one} second={two}")
        }
        "interrupt_idle_then_statement" => {
            let c = create(db)?;
            c.get_interrupt_handle().interrupt();
            let raised = c.is_interrupted();
            let n = count(&c);
            format!("raised={raised} count={n} after={}", c.is_interrupted())
        }
        "interrupt_from_update_hook" => {
            let mut c = create(db)?;
            let h = c.get_interrupt_handle();
            c.update_hook(Some(move |_: Action, _: &str, _: &str, id: i64| {
                if id == 12 {
                    h.interrupt();
                }
            }))?;
            let r = val(c.execute("INSERT INTO t SELECT id+10, x FROM t ORDER BY id", []));
            format!("{r} rows={}", count(&c))
        }
        "interrupt_from_trace" => {
            let mut c = create(db)?;
            let h = c.get_interrupt_handle();
            c.trace_v2(
                TraceEventCodes::SQLITE_TRACE_STMT,
                Some(move |_: TraceEvent<'_>| h.interrupt()),
            )?;
            format!("count={}", count(&c))
        }
        "interrupt_from_authorizer" => {
            let mut c = create(db)?;
            let h = c.get_interrupt_handle();
            c.authorizer(Some(move |_: AuthContext<'_>| {
                h.interrupt();
                Authorization::Allow
            }))?;
            batch(&c, "CREATE TABLE u(a, b, c)")
        }
        "interrupt_from_function_no_reader" | "interrupt_from_function_with_reader" => {
            let c = create(db)?;
            let h = c.get_interrupt_handle();
            c.create_scalar_function("stop", 0, FunctionFlags::SQLITE_UTF8, move |_| {
                h.interrupt();
                Ok(5i64)
            })?;
            let reader = if name.ends_with("with_reader") {
                Some(later(reading(db)?, 300, "COMMIT"))
            } else {
                None
            };
            let r = val(c.execute("INSERT INTO t(x) VALUES(stop())", []));
            if let Some(h) = reader {
                joined(h)?;
            }
            format!("{r} rows={}", count(&c))
        }
        // ---- a write that fails to commit
        "changes_after_busy_insert" => failed_commit(
            db,
            "",
            "INSERT INTO t(x) VALUES('p'),('q'),('r')",
            None,
            false,
        )?,
        "changes_after_busy_delete" => failed_commit(db, "", "DELETE FROM t", None, false)?,
        "changes_after_commit_hook_refuses_with_reader" => failed_commit(
            db,
            "",
            "INSERT INTO t(x) VALUES('p'),('q'),('r')",
            Some(true),
            false,
        )?,
        "control_changes_commit_hook_allows_with_reader" => failed_commit(
            db,
            "",
            "INSERT INTO t(x) VALUES('p'),('q'),('r')",
            Some(false),
            false,
        )?,
        "changes_after_deferred_fk_with_reader" => failed_commit(
            db,
            "CREATE TABLE f(p REFERENCES t(id) DEFERRABLE INITIALLY DEFERRED)",
            "INSERT INTO f VALUES(98),(99)",
            None,
            true,
        )?,
        "changes_after_constraint_with_reader" => {
            failed_commit(db, "", "INSERT INTO t(id) VALUES(50),(51),(1)", None, false)?
        }
        "changes_after_or_fail_with_reader" => failed_commit(
            db,
            "PRAGMA journal_mode=WAL",
            "INSERT OR FAIL INTO t(id) VALUES(50),(51),(1),(52)",
            None,
            false,
        )?,
        "open_select_failed_insert" => {
            open_select_and_failed_write(db, "INSERT INTO t VALUES(9,'n')")?
        }
        "open_select_failed_ddl" => open_select_and_failed_write(db, "CREATE TABLE u(y)")?,
        "open_select_failed_drop" => open_select_and_failed_write(db, "DROP TABLE t")?,
        // ---- what callbacks see of waiting
        "trace_waiting_select" => traced_wait(db, "BEGIN EXCLUSIVE", "SELECT count(*) FROM t")?,
        "trace_waiting_begin_immediate" => traced_wait(db, "BEGIN IMMEDIATE", "BEGIN IMMEDIATE")?,
        "trace_waiting_insert" => {
            traced_wait(db, "BEGIN IMMEDIATE", "INSERT INTO t(x) VALUES('n')")?
        }
        "trace_waiting_insert_for_reader" => traced_wait(db, READ, "INSERT INTO t(x) VALUES('n')")?,
        "control_trace_insert_no_wait" => {
            traced_wait(db, "BEGIN; SELECT 1", "INSERT INTO t(x) VALUES('n')")?
        }
        "status_run_waiting_insert" => {
            let a = create(db)?;
            let b = open(db)?;
            b.busy_timeout(ms(10_000))?;
            let mut s = b.prepare("INSERT INTO t(x) VALUES('n')")?;
            a.execute_batch("BEGIN IMMEDIATE")?;
            let h = later(a, 300, "COMMIT");
            let r = val(s.execute([]));
            joined(h)?;
            format!("{r} one_run={}", s.get_status(StatementStatus::Run) == 1)
        }
        "commit_hook_calls_autocommit_wait" | "commit_hook_calls_commit_wait" => {
            let a = create(db)?;
            let mut b = open(db)?;
            b.busy_timeout(ms(10_000))?;
            let (c, r, u) = hook_counts(&mut b)?;
            let explicit = name == "commit_hook_calls_commit_wait";
            if explicit {
                b.execute_batch("BEGIN; INSERT INTO t(x) VALUES('n')")?;
            }
            a.execute_batch(READ)?;
            let h = later(a, 300, "COMMIT");
            let done = if explicit {
                batch(&b, "COMMIT")
            } else {
                batch(&b, "INSERT INTO t(x) VALUES('n')")
            };
            joined(h)?;
            format!(
                "{done} commit={} rollback={} update={}",
                get(&c),
                get(&r),
                get(&u)
            )
        }
        "busy_handler_ends_the_reader" => {
            let a = create(db)?;
            let mut b = open(db)?;
            a.execute_batch(READ)?;
            b.busy_handler(Some(move |n: i32| {
                n < 5 && (n > 0 || a.execute_batch("COMMIT").is_ok())
            }))?;
            let r = val(b.execute("INSERT INTO t(x) VALUES('n')", []));
            format!("{r} rows={}", count(&b))
        }
        "pragma_busy_timeout_trace" => {
            let mut c = open(db)?;
            let l = traced(&mut c)?;
            let set = batch(&c, "PRAGMA busy_timeout=1234");
            let seen = take(&l);
            let read = val(int(&c, "PRAGMA busy_timeout"));
            format!("{set} {seen} {read} {}", take(&l))
        }
        "pragma_busy_timeout_authorizer" => {
            let mut c = open(db)?;
            let l = authorized(&mut c, false)?;
            let set = batch(&c, "PRAGMA busy_timeout=1234");
            let seen = take(&l);
            let read = val(int(&c, "PRAGMA busy_timeout"));
            format!("{set} {seen} {read} {}", take(&l))
        }
        "pragma_busy_timeout_denied" => {
            let mut c = open(db)?;
            c.busy_timeout(ms(77))?;
            let l = authorized(&mut c, true)?;
            let set = batch(&c, "PRAGMA busy_timeout=1234");
            let seen = take(&l);
            c.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
            format!("{set} {seen} {}", val(int(&c, "PRAGMA busy_timeout")))
        }
        "own_transaction_hidden" => {
            // (a second connection in a read transaction; nothing waits)
            let a = create(db)?;
            a.execute_batch("PRAGMA journal_mode=WAL")?;
            a.execute_batch(READ)?;
            let mut b = open(db)?;
            int(&b, "SELECT count(*) FROM t")?;
            let (t, u) = (traced(&mut b)?, authorized(&mut b, false)?);
            let (c, r, _) = hook_counts(&mut b)?;
            let w = val(b.execute("UPDATE t SET x='z' WHERE id<3", []));
            format!(
                "{w} {} {} commit={} rollback={} autocommit={}",
                take(&t),
                take(&u),
                get(&c),
                get(&r),
                b.is_autocommit()
            )
        }
        "exclusive_locking_reader_write_runs_once" => {
            let a = create(db)?;
            a.execute_batch("PRAGMA locking_mode=EXCLUSIVE; SELECT count(*) FROM t")?;
            int(&a, "SELECT count(*) FROM t")?;
            let b = open(db)?;
            b.busy_timeout(ms(200))?;
            let n = counter();
            let n1 = n.clone();
            b.create_scalar_function("f", 0, FunctionFlags::SQLITE_UTF8, move |_| Ok(add(&n1)))?;
            let r = val(b.execute("INSERT INTO t(x) VALUES(f())", []));
            format!("{r} calls={} rows={}", get(&n), count(&a))
        }
        // ---- the state between the rows of RETURNING
        "returning_state_after_first_row" => {
            let a = create(db)?;
            a.busy_timeout(ms(0))?;
            let b = open(db)?;
            let before = b.total_changes();
            let mut s = b.prepare("INSERT INTO t(x) VALUES('p'),('q') RETURNING id")?;
            let mut rows = s.query([])?;
            let first = val(rows.next().map(|r| r.is_some()));
            let state = val(b.transaction_state(Some("main")));
            let line = format!(
                "first={first} busy={} state={state} changes={} total=+{} others_see={} others_write={}",
                b.is_busy(),
                b.changes(),
                b.total_changes() - before,
                count(&a),
                val(a.execute("INSERT INTO t(x) VALUES('n')", []))
            );
            drop(rows);
            drop(s);
            format!("{line} end_changes={} rows={}", b.changes(), count(&a))
        }
        "returning_dropped_after_first_row" => {
            let mut c = create(db)?;
            let (h, r, u) = hook_counts(&mut c)?;
            {
                let mut s = c.prepare("INSERT INTO t(x) VALUES('p'),('q') RETURNING id")?;
                let mut rows = s.query([])?;
                rows.next()?;
            }
            format!(
                "commit={} rollback={} update={} changes={} rows={}",
                get(&h),
                get(&r),
                get(&u),
                c.changes(),
                count(&c)
            )
        }
        "returning_commit_refused" => {
            let mut c = create(db)?;
            c.commit_hook(Some(|| true))?;
            let mut s = c.prepare("INSERT INTO t(x) VALUES('p'),('q') RETURNING id")?;
            let mut rows = s.query([])?;
            let mut line = String::new();
            for _ in 0..3 {
                let r = rows.next().map(|r| r.is_some());
                let stop = r.is_err();
                line.push_str(&val(r));
                line.push(' ');
                if stop {
                    break;
                }
            }
            drop(rows);
            drop(s);
            format!("{line}rows={}", count(&c))
        }
        // ---- a reader and a writer in one thread
        "one_thread_reader_and_writer" => {
            let a = create(db)?;
            let b = open(db)?;
            b.busy_timeout(ms(0))?;
            a.execute_batch(READ)?;
            let mut out = Vec::new();
            for sql in [
                "BEGIN",
                "INSERT INTO t(x) VALUES('n')",
                "COMMIT",
                "INSERT INTO t(x) VALUES('m')",
            ] {
                out.push(batch(&b, sql));
            }
            let seen = count(&a);
            a.execute_batch("COMMIT")?;
            let busy = batch(&a, "BEGIN IMMEDIATE");
            out.push(batch(&b, "COMMIT"));
            format!(
                "{out:?} reader_saw={seen} other_begin={busy} rows={}",
                count(&b)
            )
        }
        "one_thread_wal_snapshot" => {
            let a = create(db)?;
            a.execute_batch("PRAGMA journal_mode=WAL")?;
            let b = open(db)?;
            a.execute_batch(READ)?;
            let w = val(b.execute("INSERT INTO t(x) VALUES('n')", []));
            let seen = count(&a);
            let stale = val(a.execute("INSERT INTO t(x) VALUES('m')", []));
            let auto = a.is_autocommit();
            a.execute_batch("COMMIT")?;
            format!(
                "{w} reader_saw={seen} write={stale} autocommit={auto} rows={}",
                count(&a)
            )
        }
        _ => return Ok(None),
    }))
}
