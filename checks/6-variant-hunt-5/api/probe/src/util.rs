//! What the programs share.
#![allow(dead_code)]
use rusqlite::{Connection, Error, OpenFlags, Result};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// An error as a program can see it: the variant, the extended code (if it
/// has one) and the message. An error without a message of its own shows the
/// text of its code, which is documented to be worded otherwise.
pub fn full(e: &Error) -> String {
    let debug = format!("{e:?}");
    let variant: String = debug.chars().take_while(|c| c.is_alphanumeric()).collect();
    match e.sqlite_extended_error_code() {
        Some(x) if matches!(e, Error::SqliteFailure(_, None)) => format!("err({variant} {x})"),
        Some(x) => format!("err({variant} {x}: {e})"),
        None => format!("err({variant}: {e})"),
    }
}

pub fn val<T: std::fmt::Debug>(r: Result<T>) -> String {
    match r {
        Ok(v) => format!("{v:?}"),
        Err(e) => full(&e),
    }
}

/// What `f` gives, or the message of its panic.
pub fn caught(f: impl FnOnce() -> String) -> String {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(s) => s,
        Err(p) => {
            let m = match (p.downcast_ref::<&str>(), p.downcast_ref::<String>()) {
                (Some(s), _) => (*s).to_string(),
                (_, Some(s)) => s.clone(),
                _ => "?".to_string(),
            };
            format!("unwinds({m})")
        }
    }
}

/// Opens a file with the default flags. QA_VFS (set for the original only,
/// see part.sh) names the VFS; without it the library's default is used.
pub fn open(path: &str) -> Result<Connection> {
    match std::env::var("QA_VFS") {
        Ok(v) => Connection::open_with_flags_and_vfs(path, OpenFlags::default(), v.as_str()),
        Err(_) => Connection::open(path),
    }
}

pub fn memory() -> Result<Connection> {
    Connection::open_in_memory()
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

pub fn text(c: &Connection, sql: &str) -> Result<String> {
    c.query_row(sql, [], |r| r.get(0))
}

pub type Log = Arc<Mutex<Vec<String>>>;

pub fn log() -> Log {
    Arc::new(Mutex::new(Vec::new()))
}

pub fn push(l: &Log, s: impl Into<String>) {
    l.lock().unwrap_or_else(|e| e.into_inner()).push(s.into());
}

/// The entries so far, and empties the log.
pub fn take(l: &Log) -> String {
    let v = std::mem::take(&mut *l.lock().unwrap_or_else(|e| e.into_inner()));
    format!("[{}]", v.join(" | "))
}

/// Says in the log when it is dropped.
pub struct Noisy(pub &'static str, pub Log);

impl Noisy {
    /// (a closure that calls it owns the whole value, not a field of it)
    pub fn no(&self) -> bool {
        false
    }
}

impl Drop for Noisy {
    fn drop(&mut self) {
        push(&self.1, self.0);
    }
}

/// The best of three runs, as `us=N`.
pub fn best(mut f: impl FnMut() -> Result<()>) -> Result<String> {
    let mut us = u128::MAX;
    for _ in 0..3 {
        let t = Instant::now();
        f()?;
        us = us.min(t.elapsed().as_micros());
    }
    Ok(format!("us={us}"))
}

/// `PROGRAM CASE DIR`: prints the case's line. Exit 3: a step that is not
/// the one under test failed, or the case is not known.
pub fn main_with(run: fn(&str, &Path) -> Result<Option<String>>) {
    let args: Vec<String> = std::env::args().collect();
    match run(&args[1], Path::new(&args[2])) {
        Ok(Some(s)) => println!("{}", s.replace(['\t', '\n'], " ")),
        Ok(None) => {
            println!("unknown case {}", args[1]);
            std::process::exit(3);
        }
        Err(e) => {
            println!("setup {}", full(&e).replace(['\t', '\n'], " "));
            std::process::exit(3);
        }
    }
}
