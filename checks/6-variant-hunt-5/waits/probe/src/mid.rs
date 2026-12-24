//! Statements that meet a lock after they have begun their work: an inner
//! pragma of another file is refused. And connections that are closed inside
//! a callback of the statement they stand in the way of.
use crate::util::*;
use rusqlite::functions::FunctionFlags;
use rusqlite::hooks::Action;
use rusqlite::{Connection, Result};
use std::sync::Mutex;

/// The number of pages of main for the first row, of the locked b for others.
const PAGES: &str =
    "(SELECT page_count>0 FROM pragma_page_count(CASE WHEN t.id>1 THEN 'b' ELSE 'main' END))";

fn mid(op: &str, dir: &str) -> Result<Option<String>> {
    let (db, other) = (format!("{dir}/a.db"), format!("{dir}/b.db"));
    let mut c = create(&db)?;
    let holder = create(&other)?;
    attach(&c, &other, "b")?;
    int(&c, "SELECT count(*) FROM b.t")?;
    let log = Log::default();
    let l = log.clone();
    let called = std::sync::atomic::AtomicI64::new(0);
    c.create_scalar_function("f", 0, FunctionFlags::SQLITE_UTF8, move |_| {
        l.push("f");
        Ok(called.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1)
    })?;
    let l = log.clone();
    c.update_hook(Some(move |_: Action, _: &str, _: &str, id: i64| {
        l.push(format!("update {id}"));
    }))?;
    holder.execute_batch("BEGIN EXCLUSIVE")?;
    let (op, refuse) = match op.strip_suffix("_refused") {
        Some(op) => (op, true),
        None => (op, false),
    };
    if !refuse {
        let l = log.clone();
        c.busy_handler(Some(move |n: i32| {
            l.push(format!("wait {n} {}", batch(&holder, "ROLLBACK")));
            n < 3
        }))?;
    } else {
        std::mem::forget(holder);
    }
    let r = match op {
        "rows" | "rows_with_function" | "returning" | "rows_in_transaction" => {
            let sql = match op {
                "rows_with_function" => format!("SELECT f(), {PAGES} FROM t ORDER BY id"),
                "returning" => {
                    format!("INSERT INTO t(x) SELECT {PAGES} FROM t ORDER BY id RETURNING id, x")
                }
                _ => format!("SELECT id, {PAGES} FROM t ORDER BY id"),
            };
            if op == "rows_in_transaction" {
                c.execute_batch("BEGIN; INSERT INTO t(x) VALUES('d')")?;
            }
            let mut stmt = c.prepare(&sql)?;
            let mut rows = stmt.query([])?;
            let mut out = Vec::new();
            loop {
                match rows.next() {
                    Ok(Some(row)) => out.push(format!(
                        "{}:{:?}",
                        row.get::<_, i64>(0)?,
                        row.get::<_, rusqlite::types::Value>(1)?
                    )),
                    Ok(None) => break,
                    Err(e) => {
                        out.push(err(&e));
                        break;
                    }
                }
            }
            out.join(" ")
        }
        "insert_select" => val(c.execute(
            &format!("INSERT INTO t(x) SELECT f()||'-'||{PAGES} FROM t ORDER BY id"),
            [],
        )),
        "insert_select_in_transaction" => {
            c.execute_batch("BEGIN")?;
            val(c.execute(
                &format!("INSERT INTO t(x) SELECT f()||'-'||{PAGES} FROM t ORDER BY id"),
                [],
            ))
        }
        "update" => val(c.execute(&format!("UPDATE t SET x=f()||'-'||{PAGES}"), [])),
        "create_table_as" => batch(
            &c,
            &format!("CREATE TABLE n AS SELECT f() AS v, {PAGES} FROM t"),
        ),
        _ => return Ok(None),
    };
    let log = log.take();
    let end = if c.is_autocommit() {
        "autocommit".to_string()
    } else {
        batch(&c, "COMMIT")
    };
    let all = text(
        &c,
        "SELECT group_concat(id||'='||x, ' ' ORDER BY id) FROM t",
    );
    Ok(Some(format!(
        "{r} {log} {end} changes={} [{all}]",
        c.total_changes()
    )))
}

fn dropped(op: &str, dir: &str, far: bool) -> Result<Option<String>> {
    // (a case of src/sess.rs, with files of its own)
    if op == "reader_in_apply_filter" {
        return Ok(None);
    }
    let db = format!("{dir}/a.db");
    // far: the writer has the file attached, the reader as its main database
    let mut c = if far {
        create(&db)?;
        attached(&db)?
    } else {
        create(&db)?
    };
    int(&c, "SELECT count(*) FROM t")?;
    let reader = Mutex::new(Some(reading(&db, false)?));
    let log = Log::default();
    if op.ends_with("_wait") {
        let l = log.clone();
        c.busy_handler(Some(move |n: i32| {
            l.push(n);
            n < 3
        }))?;
    }
    let r = match op {
        "reader_in_function" | "reader_in_function_wait" => {
            c.create_scalar_function("f", 0, FunctionFlags::SQLITE_UTF8, move |_| {
                drop(reader.lock().unwrap().take());
                Ok(7)
            })?;
            batch(&c, "INSERT INTO t(x) VALUES(f())")
        }
        "reader_in_update_hook" => {
            c.update_hook(Some(move |_: Action, _: &str, _: &str, _: i64| {
                drop(reader.lock().unwrap().take());
            }))?;
            batch(&c, "INSERT INTO t(x) VALUES('w')")
        }
        // (a script: the second statement is a call of its own)
        "reader_in_function_before_commit" => {
            c.create_scalar_function("f", 0, FunctionFlags::SQLITE_UTF8, move |_| {
                drop(reader.lock().unwrap().take());
                Ok(7)
            })?;
            batch(&c, "BEGIN; INSERT INTO t(x) VALUES(f()); COMMIT")
        }
        "reader_in_busy_handler" => {
            let l = log.clone();
            c.busy_handler(Some(move |n: i32| {
                l.push(n);
                if n == 1 {
                    drop(reader.lock().unwrap().take());
                }
                n < 5
            }))?;
            batch(&c, "INSERT INTO t(x) VALUES('w')")
        }
        _ => return Ok(None),
    };
    let left = c.is_autocommit();
    Ok(Some(format!(
        "{r} {} autocommit={left} rows={}",
        log.take(),
        count(&c)
    )))
}

pub fn case(name: &str, dir: &str) -> Result<Option<String>> {
    if let Some(op) = name.strip_prefix("mid_") {
        return mid(op, dir);
    }
    if let Some(op) = name.strip_prefix("drop_far_") {
        return dropped(op, dir, true);
    }
    if let Some(op) = name.strip_prefix("drop_") {
        return dropped(op, dir, false);
    }
    Ok(None)
}
