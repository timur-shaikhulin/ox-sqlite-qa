//! What the cases share.
use rusqlite::hooks::{Action, AuthContext, Authorization};
use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::{Connection, Error, OpenFlags, Result};
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub fn err(e: &Error) -> String {
    match e {
        Error::SqlInputError { .. } => "err(SqlInputError)".to_string(),
        _ => match (e.sqlite_error_code(), e.sqlite_extended_error_code()) {
            (Some(c), Some(x)) => format!("err({c:?},{x})"),
            _ => format!("err({e})"),
        },
    }
}

pub fn val<T: std::fmt::Debug>(r: Result<T>) -> String {
    match r {
        Ok(v) => format!("{v:?}"),
        Err(e) => err(&e),
    }
}

pub fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Opens a file with the default flags. QA_VFS (set for the original only,
/// see part.sh) names the VFS; without it the library's default is used.
pub fn open(path: &str) -> Result<Connection> {
    match std::env::var("QA_VFS") {
        Ok(v) => Connection::open_with_flags_and_vfs(path, OpenFlags::default(), v.as_str()),
        Err(_) => Connection::open(path),
    }
}

/// A new file with the table t(id, x) of three rows.
pub fn create(path: &str) -> Result<Connection> {
    let c = open(path)?;
    c.execute_batch(
        "CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t VALUES(1,'a'),(2,'b'),(3,'c')",
    )?;
    Ok(c)
}

pub fn int(c: &Connection, sql: &str) -> Result<i64> {
    c.query_row(sql, [], |r| r.get(0))
}

pub fn count(c: &Connection) -> String {
    val(int(c, "SELECT count(*) FROM t"))
}

/// Another connection of the file in a read transaction.
pub fn reading(path: &str) -> Result<Connection> {
    let c = open(path)?;
    c.execute_batch("BEGIN; SELECT count(*) FROM t")?;
    Ok(c)
}

pub fn joined<T>(h: thread::JoinHandle<T>) -> T {
    match h.join() {
        Ok(v) => v,
        Err(p) => std::panic::resume_unwind(p),
    }
}

/// Runs `sql` on `c` after `after` ms, in a thread, and gives `c` back.
pub fn later(
    c: Connection,
    after: u64,
    sql: &'static str,
) -> thread::JoinHandle<Result<Connection>> {
    thread::spawn(move || {
        thread::sleep(ms(after));
        c.execute_batch(sql)?;
        Ok(c)
    })
}

/// Interrupts `c` from a thread after `after` ms.
pub fn interrupt_later(c: &Connection, after: u64) -> thread::JoinHandle<()> {
    let h = c.get_interrupt_handle();
    thread::spawn(move || {
        thread::sleep(ms(after));
        h.interrupt();
    })
}

pub type Counter = Arc<AtomicI64>;

pub fn counter() -> Counter {
    Arc::new(AtomicI64::new(0))
}

pub fn get(c: &Counter) -> i64 {
    c.load(SeqCst)
}

pub fn add(c: &Counter) -> i64 {
    c.fetch_add(1, SeqCst) + 1
}

pub type Log = Arc<Mutex<Vec<String>>>;

pub fn log() -> Log {
    Arc::new(Mutex::new(Vec::new()))
}

pub fn push(l: &Log, s: String) {
    l.lock().unwrap().push(s);
}

/// The entries so far, and empties the log.
pub fn take(l: &Log) -> String {
    let v: Vec<String> = std::mem::take(&mut *l.lock().unwrap());
    format!("[{}]", v.join(" | "))
}

/// The number of entries so far that contain `what`.
pub fn entries(l: &Log, what: &str) -> usize {
    l.lock()
        .unwrap()
        .iter()
        .filter(|s| s.contains(what))
        .count()
}

/// Counts of the commit, rollback and update hooks.
pub fn hook_counts(c: &mut Connection) -> Result<(Counter, Counter, Counter)> {
    let (a, b, u) = (counter(), counter(), counter());
    let (a1, b1, u1) = (a.clone(), b.clone(), u.clone());
    c.commit_hook(Some(move || {
        add(&a1);
        false
    }))?;
    c.rollback_hook(Some(move || {
        add(&b1);
    }))?;
    c.update_hook(Some(move |_: Action, _: &str, _: &str, _: i64| {
        add(&u1);
    }))?;
    Ok((a, b, u))
}

/// A log of the statement and profile events of `c`.
pub fn traced(c: &mut Connection) -> Result<Log> {
    let l = log();
    let l1 = l.clone();
    let mask = TraceEventCodes::SQLITE_TRACE_STMT | TraceEventCodes::SQLITE_TRACE_PROFILE;
    c.trace_v2(
        mask,
        Some(move |e: TraceEvent<'_>| match e {
            TraceEvent::Stmt(_, sql) => push(&l1, format!("stmt {sql}")),
            TraceEvent::Profile(..) => push(&l1, "profile".to_string()),
            _ => push(&l1, "other".to_string()),
        }),
    )?;
    Ok(l)
}

/// A log of what `c` asks its authorizer; PRAGMAs are denied on request.
pub fn authorized(c: &mut Connection, deny_pragma: bool) -> Result<Log> {
    let l = log();
    let l1 = l.clone();
    c.authorizer(Some(move |a: AuthContext<'_>| {
        let s = format!("{:?}", a.action);
        let deny = deny_pragma && s.starts_with("Pragma");
        push(&l1, s);
        if deny {
            Authorization::Deny
        } else {
            Authorization::Allow
        }
    }))?;
    Ok(l)
}
