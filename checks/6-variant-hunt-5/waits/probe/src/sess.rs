//! Sessions and changesets: the calls of src/ops.rs, and an interrupt that
//! came while the connection had nothing to do.
use crate::ops::{arm, state, Lock, Op, Shared};
use crate::util::*;
use rusqlite::session::{Changeset, ConflictAction, Session};
use rusqlite::{Connection, Result};
use std::sync::Arc;

const TABLE: &str = "CREATE TABLE t(id INTEGER PRIMARY KEY, x)";

/// The insert of `n` rows from 1001.
fn rows(n: i64) -> String {
    format!(
        "WITH RECURSIVE s(i) AS (SELECT 1001 UNION ALL SELECT i+1 FROM s WHERE i<{}) \
         INSERT INTO t SELECT i, 'row '||i FROM s",
        1000 + n
    )
}

fn changes(n: i64) -> Result<Changeset> {
    let c = open(":memory:")?;
    c.execute_batch(TABLE)?;
    let mut s = Session::new(&c)?;
    s.attach(None::<&str>)?;
    c.execute_batch(&rows(n))?;
    s.changeset()
}

fn size(r: Result<Changeset>) -> String {
    let r = r.and_then(|c| {
        use rusqlite::fallible_streaming_iterator::FallibleStreamingIterator;
        let n = c.iter()?.count()?;
        Ok(n)
    });
    val(r)
}

fn apply(c: &Connection, cs: &Changeset) -> String {
    done(c.apply(cs, None::<fn(&str) -> bool>, |_, _| {
        ConflictAction::SQLITE_CHANGESET_ABORT
    }))
}

pub fn op(name: &str, s: &Arc<Shared>, dir: &str) -> Result<Option<Op>> {
    if !["apply", "changeset", "patchset", "diff"].contains(&name) {
        return Ok(None);
    }
    let mut w = create(&format!("{dir}/a.db"))?;
    let other = format!("{dir}/s.db");
    create(&other)?.execute_batch("DELETE FROM t WHERE id=3; UPDATE t SET x='s' WHERE id=2")?;
    attach(&w, &other, "s")?;
    int(&w, "SELECT count(*) FROM s.t")?;
    arm(&mut w, s)?;
    // (a session borrows its connection: one that lives as long as the case)
    let w: &'static Connection = Box::leak(Box::new(w));
    let mut lock = Lock::Exclusive;
    let call: Box<dyn FnMut() -> String> = match name {
        "apply" => {
            lock = Lock::Reader;
            let cs = changes(3)?;
            Box::new(move || apply(w, &cs))
        }
        "diff" => Box::new(move || {
            let r = Session::new(w).and_then(|mut d| {
                d.attach(None::<&str>)?;
                d.diff("s", "t")?;
                Ok(d.is_empty())
            });
            val(r)
        }),
        _ => {
            let mut d = Session::new(w)?;
            d.attach(None::<&str>)?;
            w.execute_batch("INSERT INTO t(x) VALUES('w'),('w'); DELETE FROM t WHERE id=1")?;
            let patch = name == "patchset";
            Box::new(move || size(if patch { d.patchset() } else { d.changeset() }))
        }
    };
    Ok(Some(Op {
        lock,
        call,
        timeout: Box::new(move |n| w.busy_timeout(ms(n))),
        last: Box::new(move || format!("autocommit={} {}", w.is_autocommit(), state(w))),
    }))
}

pub fn case(name: &str, dir: &str) -> Result<Option<String>> {
    // The interrupt comes while nothing runs: SQLite forgets it when the next
    // statement starts, and sessions run statements.
    let Some(op) = name.strip_prefix("idle_interrupt_") else {
        return drop_in_filter(name, dir);
    };
    let mut c = create(&format!("{dir}/a.db"))?;
    let handle = c.get_interrupt_handle();
    let r = match op {
        "apply" => {
            let cs = changes(3000)?;
            handle.interrupt();
            apply(&c, &cs)
        }
        "changeset" | "patchset" => {
            let mut s = Session::new(&c)?;
            s.attach(None::<&str>)?;
            c.execute_batch(&rows(3000))?;
            handle.interrupt();
            size(if op == "patchset" {
                s.patchset()
            } else {
                s.changeset()
            })
        }
        "diff" => {
            let other = format!("{dir}/s.db");
            create(&other)?.execute_batch(&rows(3000))?;
            attach(&c, &other, "s")?;
            let mut s = Session::new(&c)?;
            s.attach(None::<&str>)?;
            int(&c, "SELECT count(*) FROM s.t")?;
            handle.interrupt();
            let r = done(s.diff("s", "t"));
            format!("{r} {}", size(s.changeset()))
        }
        // (the same with a call that is no session's)
        "backup" => {
            c.execute_batch(&rows(3000))?;
            let mut m = open(":memory:")?;
            handle.interrupt();
            let r = val(rusqlite::backup::Backup::new(&c, &mut m)?.step(-1));
            format!("{r} rows={}", count(&m))
        }
        "restore" => {
            let other = format!("{dir}/s.db");
            create(&other)?.execute_batch(&rows(3000))?;
            handle.interrupt();
            done(c.restore("main", &other, None::<fn(rusqlite::backup::Progress)>))
        }
        _ => return Ok(None),
    };
    // (is it forgotten by now?)
    let next = val(int(
        &c,
        "SELECT count(*) FROM t a, (SELECT 1 UNION SELECT 2)",
    ));
    Ok(Some(format!("{r} next={next}")))
}

/// A changeset's filter closes the connection whose read lock would refuse
/// the changeset's commit.
fn drop_in_filter(name: &str, dir: &str) -> Result<Option<String>> {
    if name != "drop_reader_in_apply_filter" {
        return Ok(None);
    }
    let db = format!("{dir}/a.db");
    let c = create(&db)?;
    let reader = std::sync::Mutex::new(Some(reading(&db, false)?));
    let cs = changes(2)?;
    let filter = move |_: &str| {
        drop(reader.lock().unwrap().take());
        true
    };
    let r = done(c.apply(&cs, Some(filter), |_, _| {
        ConflictAction::SQLITE_CHANGESET_ABORT
    }));
    Ok(Some(format!("{r} rows={}", count(&c))))
}
