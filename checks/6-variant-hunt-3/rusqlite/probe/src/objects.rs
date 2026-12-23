//! Batches, blobs, backups, the statement cache, transactions, shared
//! in-memory databases, panics in callbacks.
use crate::util::*;
use rusqlite::backup::Backup;
use rusqlite::functions::{Aggregate, Context, FunctionFlags};
use rusqlite::hooks::{Action, AuthContext, Authorization, Wal};
use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::{Connection, DropBehavior, Result, TransactionBehavior};
use std::time::Instant;

fn text(c: &Connection, sql: &str) -> String {
    val(c.query_row(sql, [], |r| r.get::<_, String>(0)))
}

const ALL: &str = "SELECT group_concat(id||x, ',') FROM (SELECT id, x FROM t ORDER BY id)";

/// A file whose table t has a row that fills several pages of 1024 bytes.
fn paged(path: &str, pages: i64) -> Result<Connection> {
    let c = open(path)?;
    c.execute_batch("PRAGMA page_size=1024; CREATE TABLE t(id INTEGER PRIMARY KEY, x)")?;
    c.execute("INSERT INTO t VALUES(1, zeroblob(?1))", [pages * 1000])?;
    Ok(c)
}

fn step(b: &Backup<'_, '_>, n: i32) -> String {
    let r = val(b.step(n));
    let p = b.progress();
    format!("{r}:{}/{}", p.remaining, p.pagecount)
}

struct Panics(&'static str);

impl Aggregate<i64, i64> for Panics {
    fn init(&self, _: &mut Context<'_>) -> Result<i64> {
        assert!(self.0 != "init", "boom");
        Ok(0)
    }
    fn step(&self, _: &mut Context<'_>, a: &mut i64) -> Result<()> {
        assert!(self.0 != "step", "boom");
        *a += 1;
        Ok(())
    }
    fn finalize(&self, _: &mut Context<'_>, a: Option<i64>) -> Result<i64> {
        assert!(self.0 != "finalize", "boom");
        Ok(a.unwrap_or(-1))
    }
}

/// A panic in one kind of callback, then the connection's state.
fn panics(kind: &str, db: &str) -> Result<Option<String>> {
    let mut c = create(db)?;
    let insert = "INSERT INTO t(x) VALUES('n')";
    let r = match kind {
        "scalar" => {
            c.create_scalar_function(
                "f",
                0,
                FunctionFlags::SQLITE_UTF8,
                |_: &mut Context<'_>| -> Result<i64> { panic!("boom") },
            )?;
            val(c.execute("INSERT INTO t(x) VALUES(f())", []))
        }
        "aggregate_init" | "aggregate_step" | "aggregate_finalize" => {
            let phase = match kind {
                "aggregate_init" => "init",
                "aggregate_step" => "step",
                _ => "finalize",
            };
            c.create_aggregate_function("f", 1, FunctionFlags::SQLITE_UTF8, Panics(phase))?;
            let one = val(int(&c, "SELECT f(id) FROM t"));
            let two = val(int(&c, "SELECT f(id) FROM t WHERE id>99"));
            format!("{one} no_rows={two}")
        }
        "collation" => {
            c.create_collation("co", |_: &str, _: &str| panic!("boom"))?;
            text(
                &c,
                "SELECT group_concat(x) FROM (SELECT x FROM t ORDER BY x COLLATE co)",
            )
        }
        "update_hook" => {
            c.update_hook(Some(|_: Action, _: &str, _: &str, _: i64| panic!("boom")))?;
            val(c.execute(insert, []))
        }
        "rollback_hook" => {
            c.rollback_hook(Some(|| panic!("boom")))?;
            val(c.execute_batch("BEGIN; INSERT INTO t(x) VALUES('n'); ROLLBACK"))
        }
        "wal_hook" => {
            c.execute_batch("PRAGMA journal_mode=WAL")?;
            c.wal_hook(Some(|_: &mut Wal, _: i32| -> Result<()> { panic!("boom") }))?;
            val(c.execute(insert, []))
        }
        "trace" => {
            c.trace_v2(
                TraceEventCodes::SQLITE_TRACE_STMT,
                Some(|_: TraceEvent<'_>| panic!("boom")),
            )?;
            val(c.execute(insert, []))
        }
        "authorizer" => {
            c.authorizer(Some(|_: AuthContext<'_>| -> Authorization {
                panic!("boom")
            }))?;
            let r = val(c.execute(insert, []));
            c.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
            r
        }
        "busy_handler" => {
            let a = reading(db)?;
            c.busy_handler(Some(|_: i32| -> bool { panic!("boom") }))?;
            let r = val(c.execute(insert, []));
            a.execute_batch("COMMIT")?;
            r
        }
        _ => return Ok(None),
    };
    Ok(Some(format!(
        "{r} autocommit={} rows={}",
        c.is_autocommit(),
        val(open(db)?.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)))
    )))
}

fn blob_events(db: &str, auth: bool) -> Result<String> {
    let a = create(db)?;
    let mut b = open(db)?;
    int(&b, "SELECT count(*) FROM t")?;
    let l = if auth {
        authorized(&mut b, false)?
    } else {
        traced(&mut b)?
    };
    let mut blob = b.blob_open("main", "t", "x", 1, false)?;
    let opened = take(&l);
    let w = val(blob.write_at(b"Z", 0));
    let wrote = take(&l);
    let r = val(blob.close());
    let closed = take(&l);
    Ok(format!(
        "open={opened} write={w} {wrote} close={r} {closed} {}",
        text(&a, ALL)
    ))
}

pub fn case(name: &str, db: &str) -> Result<Option<String>> {
    if let Some(kind) = name.strip_prefix("panic_") {
        return panics(kind, db);
    }
    let other = format!("{db}2");
    Ok(Some(match name {
        // ---- execute_batch
        "batch_select_calls_function" => {
            let c = create(db)?;
            let n = counter();
            let n1 = n.clone();
            c.create_scalar_function("f", 1, FunctionFlags::SQLITE_UTF8, move |_| Ok(add(&n1)))?;
            let r = val(c.execute_batch("SELECT f(id) FROM t"));
            format!("{r} calls={}", get(&n))
        }
        "batch_select_error_in_second_row" => {
            let c = open(db)?;
            c.execute_batch(
                "CREATE TABLE n(a); INSERT INTO n VALUES(1),(-9223372036854775808),(2)",
            )?;
            val(c.execute_batch("SELECT abs(a) FROM n"))
        }
        "batch_incremental_vacuum" => {
            let c = open(db)?;
            c.execute_batch(
                "PRAGMA page_size=1024; PRAGMA auto_vacuum=2; CREATE TABLE t(x);
                 INSERT INTO t VALUES(zeroblob(100000)); DELETE FROM t",
            )?;
            let before = int(&c, "PRAGMA freelist_count")?;
            let r = val(c.execute_batch("PRAGMA incremental_vacuum(10)"));
            format!("{r} freed={}", before - int(&c, "PRAGMA freelist_count")?)
        }
        "batch_returning" => {
            let c = create(db)?;
            let r = val(c.execute_batch(
                "INSERT INTO t(x) VALUES('p'),('q'),('r') RETURNING id; DELETE FROM t WHERE id=1",
            ));
            format!("{r} rows={}", count(&c))
        }
        "control_batch_writes" => {
            let c = create(db)?;
            let r = val(c.execute_batch("DELETE FROM t WHERE id=1; INSERT INTO t VALUES(8,'h')"));
            format!("{r} {}", text(&c, ALL))
        }
        // ---- blobs
        "blob_trace_second_connection" => blob_events(db, false)?,
        "blob_authorizer_second_connection" => blob_events(db, true)?,
        "blob_commit_hook_refuses" => {
            let a = create(db)?;
            let mut b = open(db)?;
            b.commit_hook(Some(|| true))?;
            let mut blob = b.blob_open("main", "t", "x", 1, false)?;
            let w = val(blob.write_at(b"Z", 0));
            let r = val(blob.close());
            format!("{w} {r} autocommit={} {}", b.is_autocommit(), text(&a, ALL))
        }
        "blob_close_waits_for_reader" => {
            let c = create(db)?;
            c.busy_timeout(ms(10_000))?;
            let h = later(reading(db)?, 300, "COMMIT");
            let mut blob = c.blob_open("main", "t", "x", 1, false)?;
            let w = val(blob.write_at(b"Z", 0));
            let r = val(blob.close());
            format!("{w} {r} {}", text(&joined(h)?, ALL))
        }
        "blob_dropped_with_reader" => {
            let c = create(db)?;
            c.busy_timeout(ms(0))?;
            let a = reading(db)?;
            {
                let mut blob = c.blob_open("main", "t", "x", 1, false)?;
                blob.write_at(b"Z", 0)?;
            }
            let auto = c.is_autocommit();
            a.execute_batch("COMMIT")?;
            format!("autocommit={auto} {}", text(&a, ALL))
        }
        "blob_open_state" => {
            let a = create(db)?;
            a.busy_timeout(ms(0))?;
            let b = open(db)?;
            let mut blob = b.blob_open("main", "t", "x", 1, false)?;
            blob.write_at(b"Z", 0)?;
            let line = format!(
                "state={} busy={} autocommit={} others_write={} others_see={}",
                val(b.transaction_state(Some("main"))),
                b.is_busy(),
                b.is_autocommit(),
                val(a.execute("INSERT INTO t VALUES(9,'n')", [])),
                text(&a, ALL)
            );
            let r = val(blob.close());
            format!("{line} close={r} {}", text(&a, ALL))
        }
        "blob_and_insert_with_reader" => {
            let c = create(db)?;
            c.busy_timeout(ms(0))?;
            let a = reading(db)?;
            let mut blob = c.blob_open("main", "t", "x", 1, false)?;
            let w = val(blob.write_at(b"Z", 0));
            let i = val(c.execute("INSERT INTO t VALUES(9,'n')", []));
            let again = val(blob.write_at(b"Y", 0));
            let r = val(blob.close());
            a.execute_batch("COMMIT")?;
            format!("{w} insert={i} write={again} close={r} {}", text(&a, ALL))
        }
        "blob_expired_by_update" => {
            let c = create(db)?;
            let _second = open(db)?;
            let mut blob = c.blob_open("main", "t", "x", 1, false)?;
            c.execute("UPDATE t SET x='zz' WHERE id=1", [])?;
            let w = val(blob.write_at(b"Q", 0));
            let mut buf = [0u8; 1];
            let r = val(blob.read_at(&mut buf, 0));
            let missing = val(blob.reopen(77));
            let re = val(blob.reopen(2));
            let w2 = val(blob.write_at(b"Q", 0));
            let end = val(blob.close());
            format!(
                "write={w} read={r} missing={missing} reopen={re} write={w2} close={end} {}",
                text(&c, ALL)
            )
        }
        "blob_in_savepoint_rolled_back" => {
            let c = create(db)?;
            let _second = open(db)?;
            c.execute_batch("SAVEPOINT s")?;
            let mut blob = c.blob_open("main", "t", "x", 1, false)?;
            let w = val(blob.write_at(b"Q", 0));
            let back = val(c.execute_batch("ROLLBACK TO s"));
            let w2 = val(blob.write_at(b"R", 0));
            let end = val(blob.close());
            let rel = val(c.execute_batch("RELEASE s"));
            format!(
                "{w} back={back} write={w2} close={end} release={rel} {}",
                text(&c, ALL)
            )
        }
        // ---- backup
        "backup_source_denies_pragma" => {
            let mut from = create(db)?;
            let mut to = open(&other)?;
            let l = authorized(&mut from, true)?;
            let r = match Backup::new(&from, &mut to) {
                Ok(b) => format!("{} {}", step(&b, 1), step(&b, -1)),
                Err(e) => err(&e),
            };
            format!("{r} source_asked={} {}", take(&l), text(&to, ALL))
        }
        "backup_trace" => {
            let mut from = create(db)?;
            let mut to = open(&other)?;
            let (f, t) = (traced(&mut from)?, traced(&mut to)?);
            {
                let b = Backup::new(&from, &mut to)?;
                b.step(1)?;
                b.step(-1)?;
            }
            format!("source={} destination={}", take(&f), take(&t))
        }
        "backup_source_written_between_steps" => {
            let from = paged(db, 12)?;
            let mut to = open(&other)?;
            let mut line = Vec::new();
            {
                let b = Backup::new(&from, &mut to)?;
                line.push(step(&b, 0));
                line.push(step(&b, 5));
                from.execute("INSERT INTO t VALUES(2, zeroblob(3000))", [])?;
                line.push(step(&b, 5));
                line.push(step(&b, 5));
                from.execute("UPDATE t SET x='s' WHERE id=2", [])?;
                line.push(step(&b, 100));
                line.push(step(&b, 100));
            }
            let sum = "SELECT count(*)||':'||sum(length(x)) FROM t";
            format!("{line:?} {} {}", text(&from, sum), text(&to, sum))
        }
        "backup_source_written_by_other_connection" => {
            let from = paged(db, 12)?;
            let w = open(db)?;
            let mut to = open(&other)?;
            let mut line = Vec::new();
            {
                let b = Backup::new(&from, &mut to)?;
                line.push(step(&b, 5));
                w.execute("INSERT INTO t VALUES(2, zeroblob(3000))", [])?;
                line.push(step(&b, 5));
                line.push(step(&b, 100));
                line.push(step(&b, 100));
            }
            let sum = "SELECT count(*)||':'||sum(length(x)) FROM t";
            format!("{line:?} {} {}", text(&from, sum), text(&to, sum))
        }
        "backup_to_memory_other_page_size" => {
            let from = paged(db, 12)?;
            let mut to = Connection::open_in_memory()?;
            to.execute_batch("PRAGMA page_size=4096; CREATE TABLE old(y)")?;
            let r = {
                let b = Backup::new(&from, &mut to)?;
                format!("{} {}", step(&b, 3), step(&b, -1))
            };
            format!(
                "{r} page_size={} {}",
                val(int(&to, "PRAGMA page_size")),
                val(int(&to, "SELECT count(*) FROM sqlite_schema"))
            )
        }
        "backup_unknown_names" => {
            let from = create(db)?;
            let mut to = open(&other)?;
            let a = Backup::new_with_names(&from, "nope", &mut to, "main")
                .err()
                .map(|e| format!("{} {e}", err(&e)));
            let b = Backup::new_with_names(&from, "main", &mut to, "nope")
                .err()
                .map(|e| format!("{} {e}", err(&e)));
            format!("{a:?} {b:?}")
        }
        "backup_destination_in_transaction" => {
            let from = create(db)?;
            let mut to = open(&other)?;
            to.execute_batch("CREATE TABLE old(y); BEGIN; SELECT count(*) FROM old")?;
            let r = match Backup::new(&from, &mut to) {
                Ok(b) => step(&b, -1),
                Err(e) => format!("{} {e}", err(&e)),
            };
            format!("{r} autocommit={}", to.is_autocommit())
        }
        "backup_source_exclusively_locked" => {
            let from = create(db)?;
            from.busy_timeout(ms(50))?;
            int(&from, "SELECT count(*) FROM t")?;
            let w = open(db)?;
            let mut to = open(&other)?;
            to.busy_timeout(ms(50))?;
            w.execute_batch("BEGIN EXCLUSIVE")?;
            let r = {
                let b = Backup::new(&from, &mut to)?;
                let one = step(&b, -1);
                w.execute_batch("COMMIT")?;
                format!("{one} {}", step(&b, -1))
            };
            format!("{r} {}", text(&to, ALL))
        }
        "backup_from_temp" => {
            let from = open(db)?;
            from.execute_batch("CREATE TEMP TABLE t(id, x); INSERT INTO t VALUES(1,'a')")?;
            let mut to = open(&other)?;
            let r = {
                let b = Backup::new_with_names(&from, "temp", &mut to, "main")?;
                val(b.step(-1))
            };
            format!("{r} {}", text(&to, ALL))
        }
        "backup_dropped_midway" => {
            let from = paged(db, 12)?;
            let mut to = create(&other)?;
            let r = {
                let b = Backup::new(&from, &mut to)?;
                step(&b, 4)
            };
            format!(
                "{r} {} source_write={}",
                text(&to, ALL),
                val(from.execute("DELETE FROM t", []))
            )
        }
        "backup_destination_read_between_steps" => {
            let from = paged(db, 12)?;
            let mut to = create(&other)?;
            let reader = open(&other)?;
            reader.busy_timeout(ms(0))?;
            let r = {
                let b = Backup::new(&from, &mut to)?;
                let one = step(&b, 4);
                let seen = count(&reader);
                format!("{one} others_see={seen} {}", step(&b, -1))
            };
            format!("{r} {}", count(&reader))
        }
        // ---- the statement cache and changed schemas
        "cache_parameters_cleared" => {
            let c = create(db)?;
            {
                let mut s = c.prepare_cached("SELECT coalesce(?1, 'none')")?;
                s.raw_bind_parameter(1usize, "set")?;
                s.raw_query().next()?;
            }
            let mut s = c.prepare_cached("SELECT coalesce(?1, 'none')")?;
            let mut rows = s.raw_query();
            let got = match rows.next()? {
                Some(r) => r.get::<_, String>(0)?,
                None => "no row".to_string(),
            };
            got
        }
        "cache_partly_read_then_drop_table" => {
            let c = create(db)?;
            {
                let mut s = c.prepare_cached("SELECT id FROM t")?;
                s.query([])?.next()?;
            }
            let d = val(c.execute_batch("DROP TABLE t"));
            let again = c.prepare_cached("SELECT id FROM t").map(|_| "prepared");
            // (a kept statement is given without being prepared again)
            let again = match again {
                Ok(_) => val(c
                    .prepare_cached("SELECT id FROM t")
                    .and_then(|mut s| s.query_row([], |r| r.get::<_, i64>(0)))),
                Err(e) => err(&e),
            };
            format!("drop={d} again={again}")
        }
        "cache_star_after_other_connection_adds_column" => {
            let c = create(db)?;
            let b = open(db)?;
            let sql = "SELECT * FROM t WHERE id=2";
            let mut line = Vec::new();
            for round in 0..3 {
                {
                    let mut s = c.prepare_cached(sql)?;
                    let n = s.column_count();
                    let mut rows = s.query([])?;
                    let got = match rows.next()? {
                        Some(r) => {
                            let st: &rusqlite::Statement<'_> = r.as_ref();
                            st.column_count()
                        }
                        None => 0,
                    };
                    drop(rows);
                    let names: Vec<String> = s.column_names().map(str::to_string).collect();
                    line.push(format!("{n}:{got}:{names:?}"));
                }
                b.execute_batch(&format!("ALTER TABLE t ADD COLUMN c{round} DEFAULT 5"))?;
            }
            line.join(" ")
        }
        "kept_statement_after_schema_change_with_reader" => {
            let a = create(db)?;
            a.execute_batch("PRAGMA journal_mode=WAL")?;
            let b = open(db)?;
            let mut s = b.prepare("INSERT INTO t(id, x) VALUES(?1, 'k')")?;
            s.execute([10])?;
            a.execute_batch("CREATE TABLE u(y); CREATE INDEX i ON t(x)")?;
            a.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            let one = val(s.execute([11]));
            let two = val(s.execute([10]));
            a.execute_batch("COMMIT; DROP TABLE t; BEGIN; SELECT count(*) FROM u")?;
            let three = val(s.execute([12]));
            format!("{one} {two} {three} autocommit={}", b.is_autocommit())
        }
        "cache_capacity_and_discard" => {
            let c = create(db)?;
            c.set_prepared_statement_cache_capacity(1);
            let mut line = Vec::new();
            for sql in ["SELECT 1", "SELECT 2", "SELECT 1"] {
                line.push(val(c
                    .prepare_cached(sql)?
                    .query_row([], |r| r.get::<_, i64>(0))));
            }
            c.prepare_cached("SELECT 1")?.discard();
            c.set_prepared_statement_cache_capacity(0);
            line.push(val(c
                .prepare_cached("SELECT 3")?
                .query_row([], |r| r.get::<_, i64>(0))));
            c.flush_prepared_statement_cache();
            format!("{line:?} close={}", c.close().is_ok())
        }
        // ---- transactions
        "transaction_commit_fails_with_reader" => {
            let a = create(db)?;
            let mut b = open(db)?;
            b.busy_timeout(ms(0))?;
            a.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            let r = {
                let tx = b.transaction()?;
                tx.execute("INSERT INTO t VALUES(9,'n')", [])?;
                val(tx.commit())
            };
            a.execute_batch("COMMIT")?;
            format!("{r} autocommit={} {}", b.is_autocommit(), text(&a, ALL))
        }
        "drop_behavior_commit_with_reader" => {
            let a = create(db)?;
            let mut b = open(db)?;
            b.busy_timeout(ms(0))?;
            a.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            {
                let mut tx = b.transaction()?;
                tx.set_drop_behavior(DropBehavior::Commit);
                tx.execute("INSERT INTO t VALUES(9,'n')", [])?;
            }
            let auto = b.is_autocommit();
            a.execute_batch("COMMIT")?;
            format!("autocommit={auto} {}", text(&a, ALL))
        }
        "drop_behaviors" => {
            let mut c = create(db)?;
            let mut line = Vec::new();
            for (i, d) in [
                DropBehavior::Rollback,
                DropBehavior::Commit,
                DropBehavior::Ignore,
            ]
            .into_iter()
            .enumerate()
            {
                {
                    let mut tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
                    tx.set_drop_behavior(d);
                    tx.execute("INSERT INTO t VALUES(?1,'n')", [20 + i as i64])?;
                    let mut sp = tx.savepoint()?;
                    sp.set_drop_behavior(d);
                    sp.execute("INSERT INTO t VALUES(?1,'s')", [30 + i as i64])?;
                }
                line.push(format!("{}:{}", c.is_autocommit(), text(&c, ALL)));
            }
            line.push(val(c.transaction().map(|_| ())));
            line.join(" ")
        }
        "savepoints_nested" => {
            let mut c = create(db)?;
            let mut line = Vec::new();
            {
                let mut a = c.savepoint()?;
                a.execute("INSERT INTO t VALUES(20,'a')", [])?;
                {
                    let mut b = a.savepoint_with_name("we\"ird")?;
                    b.execute("INSERT INTO t VALUES(21,'b')", [])?;
                    line.push(val(b.rollback()));
                    b.execute("INSERT INTO t VALUES(22,'c')", [])?;
                    line.push(val(b.commit()));
                }
                {
                    let b = a.savepoint()?;
                    b.execute("INSERT INTO t VALUES(23,'d')", [])?;
                }
                line.push(val(a.commit()));
            }
            format!(
                "{line:?} autocommit={} {}",
                c.is_autocommit(),
                text(&c, ALL)
            )
        }
        "savepoint_release_fails_with_reader" => {
            let a = create(db)?;
            let mut b = open(db)?;
            b.busy_timeout(ms(0))?;
            a.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            let r = {
                let sp = b.savepoint()?;
                sp.execute("INSERT INTO t VALUES(9,'n')", [])?;
                val(sp.commit())
            };
            let auto = b.is_autocommit();
            a.execute_batch("COMMIT")?;
            let end = val(b.execute_batch("COMMIT"));
            format!("{r} autocommit={auto} commit={end} {}", text(&a, ALL))
        }
        "rollback_with_open_select" => {
            let c = create(db)?;
            let _second = reading(db)?;
            c.execute_batch("BEGIN; INSERT INTO t VALUES(9,'n')")?;
            let mut s = c.prepare("SELECT id FROM t")?;
            let mut rows = s.query([])?;
            rows.next()?;
            let r = val(c.execute_batch("ROLLBACK"));
            let next = val(rows.next().map(|r| r.is_some()));
            format!("{r} next={next}")
        }
        // ---- shared in-memory databases
        "shared_memory_table_locked" => {
            let uri = "file:m1?mode=memory&cache=shared";
            let a = Connection::open(uri)?;
            let b = Connection::open(uri)?;
            b.busy_timeout(ms(3_000))?;
            a.execute_batch(
                "CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t VALUES(1,'a')",
            )?;
            let start = Instant::now();
            let mut line = Vec::new();
            a.execute_batch("BEGIN; INSERT INTO t VALUES(2,'b')")?;
            line.push(count(&b));
            line.push(val(b.execute("INSERT INTO t VALUES(3,'c')", [])));
            b.execute_batch("PRAGMA read_uncommitted=1")?;
            line.push(count(&b));
            a.execute_batch("COMMIT; BEGIN")?;
            int(&a, "SELECT count(*) FROM t")?;
            line.push(val(b.execute("INSERT INTO t VALUES(3,'c')", [])));
            a.execute_batch("COMMIT")?;
            line.push(val(b.execute("INSERT INTO t VALUES(3,'c')", [])));
            let waited = start.elapsed() > ms(2_000);
            format!("{line:?} waited={waited} {}", text(&a, ALL))
        }
        "shared_memory_schema_locked" => {
            let uri = "file:m2?mode=memory&cache=shared";
            let a = Connection::open(uri)?;
            let b = Connection::open(uri)?;
            a.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x)")?;
            a.execute_batch("BEGIN; CREATE TABLE u(y)")?;
            let one = count(&b);
            let two = val(b.execute_batch("CREATE TABLE v(z)"));
            a.execute_batch("ROLLBACK")?;
            format!(
                "{one} {two} {} {}",
                count(&b),
                val(b.execute_batch("CREATE TABLE v(z)"))
            )
        }
        "shared_memory_lifetime" => {
            let uri = "file:m3?mode=memory&cache=shared";
            let a = Connection::open(uri)?;
            a.execute_batch(
                "CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t VALUES(1,'a')",
            )?;
            let b = Connection::open(uri)?;
            drop(a);
            let kept = count(&b);
            let apart = val(int(
                &Connection::open("file:m4?mode=memory&cache=shared")?,
                "SELECT count(*) FROM sqlite_schema",
            ));
            drop(b);
            let gone = val(int(
                &Connection::open(uri)?,
                "SELECT count(*) FROM sqlite_schema",
            ));
            format!("kept={kept} other_name={apart} after_last={gone}")
        }
        "shared_memory_hooks_and_functions" => {
            let uri = "file:m5?mode=memory&cache=shared";
            let mut a = Connection::open(uri)?;
            a.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x)")?;
            let mut b = Connection::open(uri)?;
            let (ca, _, ua) = hook_counts(&mut a)?;
            let (cb, _, ub) = hook_counts(&mut b)?;
            a.create_scalar_function("f", 0, FunctionFlags::SQLITE_UTF8, |_| Ok(7i64))?;
            let one = val(a.execute("INSERT INTO t(x) VALUES(f())", []));
            let two = val(b.execute("INSERT INTO t(x) VALUES(f())", []));
            let three = val(b.execute("INSERT INTO t(x) VALUES('b')", []));
            format!(
                "{one} {two} {three} a={}/{} b={}/{} changes={}/{}",
                get(&ca),
                get(&ua),
                get(&cb),
                get(&ub),
                a.total_changes(),
                b.total_changes()
            )
        }
        "memdb_writer_waits_for_reader" => {
            let uri = "file:/m6?vfs=memdb";
            let a = Connection::open(uri)?;
            a.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x)")?;
            let b = Connection::open(uri)?;
            b.busy_timeout(ms(10_000))?;
            let n = counter();
            let n1 = n.clone();
            b.create_scalar_function("f", 0, FunctionFlags::SQLITE_UTF8, move |_| Ok(add(&n1)))?;
            a.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            let h = later(a, 300, "COMMIT");
            let r = val(b.execute("INSERT INTO t(x) VALUES(f())", []));
            let a = joined(h)?;
            format!("{r} calls={} rows={}", get(&n), count(&a))
        }
        _ => return Ok(None),
    }))
}
