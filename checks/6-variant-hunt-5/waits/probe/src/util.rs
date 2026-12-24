//! What the cases share.
use rusqlite::{Connection, Error, ErrorCode, OpenFlags, Result};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub fn err(e: &Error) -> String {
    match (e.sqlite_error_code(), e.sqlite_extended_error_code()) {
        (Some(c), Some(x)) => format!("err({c:?},{x})"),
        _ => format!("err({e})"),
    }
}

pub fn val<T: std::fmt::Debug>(r: Result<T>) -> String {
    match r {
        Ok(v) => format!("{v:?}"),
        Err(e) => err(&e),
    }
}

/// "ok", or the error.
pub fn done<T>(r: Result<T>) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(e) => err(&e),
    }
}

pub fn is_busy(e: &Error) -> bool {
    e.sqlite_error_code() == Some(ErrorCode::DatabaseBusy)
}

pub fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Opens a file with the default flags. QA_VFS (set for the original only,
/// see part.sh) names the VFS; without it the library's default is used.
/// An attached file gets the VFS of its connection. No busy timeout.
pub fn open(path: &str) -> Result<Connection> {
    let c = match std::env::var("QA_VFS") {
        Ok(v) => Connection::open_with_flags_and_vfs(path, OpenFlags::default(), v.as_str())?,
        Err(_) => Connection::open(path)?,
    };
    c.busy_timeout(ms(0))?;
    Ok(c)
}

pub fn attach(c: &Connection, path: &str, name: &str) -> Result<()> {
    c.execute_batch(&format!("ATTACH '{path}' AS {name}"))
}

/// The file as `x` of a connection whose own database is in memory. For
/// ox-rusqlite it belongs to another instance of the library than `open`'s;
/// for the original it is one more connection.
pub fn attached(path: &str) -> Result<Connection> {
    let c = open(":memory:")?;
    attach(&c, path, "x")?;
    Ok(c)
}

/// One of the two.
pub fn opened(path: &str, by_attach: bool) -> Result<Connection> {
    if by_attach {
        attached(path)
    } else {
        open(path)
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

/// The same in WAL mode; no sync, the cases do not test power failures.
pub fn create_wal(path: &str) -> Result<Connection> {
    let c = create(path)?;
    c.execute_batch("PRAGMA synchronous=OFF; PRAGMA journal_mode=WAL")?;
    Ok(c)
}

/// Begins a transaction that reads t.
pub fn begin_read(c: &Connection) -> Result<()> {
    c.execute_batch("BEGIN")?;
    int(c, "SELECT count(*) FROM t")?;
    Ok(())
}

/// A connection that reads t of the file, until its COMMIT.
pub fn reading(path: &str, by_attach: bool) -> Result<Connection> {
    let c = opened(path, by_attach)?;
    begin_read(&c)?;
    Ok(c)
}

pub fn int(c: &Connection, sql: &str) -> Result<i64> {
    c.query_row(sql, [], |r| r.get(0))
}

pub fn text(c: &Connection, sql: &str) -> String {
    match c.query_row(sql, [], |r| r.get::<_, String>(0)) {
        Ok(s) => s,
        Err(e) => err(&e),
    }
}

pub fn count(c: &Connection) -> String {
    val(int(c, "SELECT count(*) FROM t"))
}

pub fn batch(c: &Connection, sql: &str) -> String {
    done(c.execute_batch(sql))
}

pub fn joined<T>(h: thread::JoinHandle<T>) -> T {
    match h.join() {
        Ok(v) => v,
        Err(p) => std::panic::resume_unwind(p),
    }
}

/// Repeats `f` while it is refused as busy, for 40 seconds at most.
pub fn insist<T>(mut f: impl FnMut() -> Result<T>) -> Result<T> {
    let start = std::time::Instant::now();
    loop {
        match f() {
            Err(e) if is_busy(&e) && start.elapsed() < Duration::from_secs(40) => {
                thread::sleep(ms(1));
            }
            r => return r,
        }
    }
}

/// What the callbacks saw, in order.
#[derive(Clone, Default)]
pub struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    pub fn push(&self, s: impl ToString) {
        self.0.lock().unwrap().push(s.to_string());
    }
    /// What is in it, which it then has no more.
    pub fn take(&self) -> String {
        format!("[{}]", self.0.lock().unwrap().split_off(0).join(" "))
    }
}
