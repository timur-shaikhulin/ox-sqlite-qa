//! A program built with rusqlite's feature `unlock_notify`: a prepare and a
//! step wait for a table that another connection of the shared cache has
//! locked, other calls do not.
use crate::util::*;
use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags, Result};
use std::thread;

fn shared() -> Result<Connection> {
    let c = Connection::open_with_flags(
        "file:waits?mode=memory&cache=shared",
        OpenFlags::default() | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_SHARED_CACHE,
    )?;
    c.busy_timeout(ms(0))?;
    Ok(c)
}

pub fn case(name: &str) -> Result<Option<String>> {
    let Some(name) = name.strip_prefix("unlock_") else {
        return Ok(None);
    };
    let (op, released) = match name.strip_suffix("_released") {
        Some(op) => (op, true),
        None => (name, false),
    };
    let w = shared()?;
    w.execute_batch(
        "CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t VALUES(1,'a'),(2,'b'),(3,'c')",
    )?;
    let c = shared()?;
    if op != "fresh_table_exists" {
        int(&c, "SELECT count(*) FROM t")?;
    }
    // a lock on t, or on the schema as well
    w.execute_batch("BEGIN IMMEDIATE; INSERT INTO t(x) VALUES('w')")?;
    if op == "fresh_table_exists" {
        w.execute_batch("CREATE TABLE u(x)")?;
    }
    let mut keep = None;
    let releaser = if released {
        Some(thread::spawn(move || {
            thread::sleep(ms(400));
            batch(&w, "COMMIT")
        }))
    } else {
        keep = Some(w);
        None
    };
    let r = match op {
        "select" => count(&c),
        "blob_open" => done(c.blob_open("main", "t", "x", 1, true)),
        "fresh_table_exists" => val(c.table_exists(Some("main"), "t")),
        "backup_source" => {
            let mut m = Connection::open_in_memory()?;
            let r = val(Backup::new(&c, &mut m)?.step(-1));
            r
        }
        _ => return Ok(None),
    };
    let end = match (releaser, &keep) {
        (Some(h), _) => joined(h),
        (None, Some(w)) => batch(w, "COMMIT"),
        _ => String::new(),
    };
    Ok(Some(format!("{r} commit={end} rows={}", count(&c))))
}
