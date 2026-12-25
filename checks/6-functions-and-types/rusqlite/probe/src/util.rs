#![allow(dead_code)]
use rusqlite::{Connection, Error, Result};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Formats an Error stably across rusqlite and ox-rusqlite.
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

pub fn memory() -> Result<Connection> {
    Connection::open_in_memory()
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

pub fn take(l: &Log) -> String {
    let v = std::mem::take(&mut *l.lock().unwrap_or_else(|e| e.into_inner()));
    format!("[{}]", v.join(" | "))
}

pub struct Track {
    pub tag: String,
    pub log: Log,
}

impl Track {
    pub fn new(tag: impl Into<String>, log: &Log) -> Self {
        Self { tag: tag.into(), log: log.clone() }
    }
}

impl Drop for Track {
    fn drop(&mut self) {
        push(&self.log, format!("drop:{}", self.tag));
    }
}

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
