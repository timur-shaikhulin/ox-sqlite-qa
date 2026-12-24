//! Rollback journal: a write that cannot commit while another connection
//! reads. SQLite runs the statement once and waits (or fails) at the commit.
//! In the once_ cases the reader belongs to another instance of ox-rusqlite.
use crate::util::*;
use rusqlite::{Connection, Result};

const READ: &str = "BEGIN; SELECT count(*) FROM t";
const LAST: &str = "SELECT x FROM t ORDER BY id DESC LIMIT 1";
const INSERT: &str = "INSERT INTO t(x) VALUES(f())";

/// One write of `w` that gets no lock in 200 ms: its result, what ran, and
/// the rows left.
fn refused(w: &mut Connection, op: impl FnOnce(&Connection) -> String) -> Result<String> {
    w.busy_timeout(ms(200))?;
    let n = watch(w)?;
    let r = op(&*w);
    Ok(format!("{r} {} rows={}", n.show(), count(w)))
}

fn insert(c: &Connection) -> String {
    val(c.execute(INSERT, []))
}

pub fn case(name: &str, db: &str) -> Result<Option<String>> {
    let line = match name {
        "once_insert_refused" => {
            let mut w = create(db)?;
            let r = attached(db)?;
            r.execute_batch(READ)?;
            let s = refused(&mut w, insert)?;
            format!("{s} reader={}", count(&r))
        }
        "once_insert_waits" => {
            let mut w = create(db)?;
            let r = attached(db)?;
            r.execute_batch(READ)?;
            w.busy_timeout(ms(10_000))?;
            let n = watch(&mut w)?;
            let h = later(r, 300, "COMMIT");
            let done = insert(&w);
            let r = joined(h)?;
            format!(
                "{done} {} stored={} reader={}",
                n.show(),
                val(int(&w, LAST)),
                count(&r)
            )
        }
        "once_update_refused" => {
            let mut w = create(db)?;
            let r = attached(db)?;
            r.execute_batch(READ)?;
            let s = refused(&mut w, |c| val(c.execute("UPDATE t SET x=f()", [])))?;
            format!("{s} first={}", text(&w, "SELECT x FROM t WHERE id=1"))
        }
        "once_trigger_refused" => {
            let mut w = create(db)?;
            let r = attached(db)?;
            w.execute_batch(
                "CREATE TABLE l(v); \
                 CREATE TRIGGER g AFTER INSERT ON t BEGIN INSERT INTO l VALUES(f()); END",
            )?;
            r.execute_batch(READ)?;
            let s = refused(&mut w, |c| {
                val(c.execute("INSERT INTO t(x) VALUES('n')", []))
            })?;
            format!("{s} log={}", val(int(&w, "SELECT count(*) FROM l")))
        }
        "once_batch_refused" => {
            let mut w = create(db)?;
            let r = attached(db)?;
            r.execute_batch(READ)?;
            refused(&mut w, |c| batch(c, INSERT))?
        }
        "once_cached_statement_refused" => {
            let mut w = create(db)?;
            let r = attached(db)?;
            r.execute_batch(READ)?;
            refused(&mut w, |c| {
                val(c.prepare_cached(INSERT).and_then(|mut s| s.execute([])))
            })?
        }
        "once_returning_refused" => {
            let mut w = create(db)?;
            let r = attached(db)?;
            r.execute_batch(READ)?;
            refused(&mut w, |c| {
                let sql = "INSERT INTO t(x) VALUES(f()) RETURNING x";
                val(c.query_row(sql, [], |r| r.get::<_, i64>(0)))
            })?
        }
        // (the writer is the one with the attached file)
        "once_attached_writer_refused" => {
            let r = create(db)?;
            let mut w = attached(db)?;
            r.execute_batch(READ)?;
            refused(&mut w, insert)?
        }
        "once_two_attached_refused" => {
            drop(create(db)?);
            let r = attached(db)?;
            let mut w = attached(db)?;
            r.execute_batch(READ)?;
            refused(&mut w, insert)?
        }
        // (the reader has the file through a hard link: locks are the file's)
        "once_hard_link_refused" => {
            let mut w = create(db)?;
            let link = format!("{db}.link");
            std::fs::hard_link(db, &link).expect("hard link");
            let r = open(&link)?;
            r.execute_batch(READ)?;
            refused(&mut w, insert)?
        }
        // (the reader keeps its lock without a transaction)
        "once_exclusive_mode_refused" => {
            let mut w = create(db)?;
            let r = attached(db)?;
            r.execute_batch("PRAGMA x.locking_mode=EXCLUSIVE; SELECT count(*) FROM t")?;
            refused(&mut w, insert)?
        }
        // (the file that is read is not the writer's main one)
        "once_second_file_refused" => {
            let other = format!("{db}.two");
            drop(create(&other)?);
            let mut w = open(db)?;
            attach(&w, &other, "o")?;
            let r = attached(&other)?;
            r.execute_batch(READ)?;
            refused(&mut w, insert)?
        }
        "once_explicit_commit" => {
            let mut w = create(db)?;
            let r = attached(db)?;
            r.execute_batch(READ)?;
            w.busy_timeout(ms(100))?;
            let n = watch(&mut w)?;
            let a = batch(&w, "BEGIN; INSERT INTO t(x) VALUES(f())");
            let b = batch(&w, "COMMIT");
            r.execute_batch("COMMIT")?;
            let c = batch(&w, "COMMIT");
            format!("{a} {b} {c} {} rows={}", n.show(), count(&r))
        }
        "once_savepoint_release" => {
            let mut w = create(db)?;
            let r = attached(db)?;
            r.execute_batch(READ)?;
            w.busy_timeout(ms(100))?;
            let n = watch(&mut w)?;
            let a = batch(&w, "SAVEPOINT s; INSERT INTO t(x) VALUES(f())");
            let b = batch(&w, "RELEASE s");
            r.execute_batch("COMMIT")?;
            let c = batch(&w, "RELEASE s");
            format!("{a} {b} {c} {} rows={}", n.show(), count(&r))
        }
        "control_once_same_instance" => {
            let mut w = create(db)?;
            let r = open(db)?;
            r.execute_batch(READ)?;
            refused(&mut w, insert)?
        }
        "control_once_wal_reader" => {
            let mut w = create_wal(db)?;
            let r = attached(db)?;
            r.execute_batch(READ)?;
            let s = refused(&mut w, insert)?;
            format!("{s} reader={}", count(&r))
        }
        // A commit that waits keeps new readers out until it is done.
        "pending_keeps_readers_out" => {
            let a = create(db)?;
            let w = attached(db)?;
            let n = attached(db)?;
            a.execute_batch(READ)?;
            let one = batch(&w, "BEGIN; INSERT INTO t(x) VALUES('n')");
            let two = batch(&w, "COMMIT");
            let new = count(&n);
            a.execute_batch("COMMIT")?;
            let own = count(&a);
            let three = batch(&w, "COMMIT");
            format!(
                "{one} {two} new={new} own={own} {three} {} {}",
                count(&a),
                count(&n)
            )
        }
        _ => return Ok(None),
    };
    Ok(Some(line))
}
