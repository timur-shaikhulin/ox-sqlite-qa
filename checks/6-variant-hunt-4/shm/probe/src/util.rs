//! What the cases share.
use rusqlite::functions::FunctionFlags;
use rusqlite::hooks::Action;
use rusqlite::{Connection, Error, ErrorCode, OpenFlags, Result};
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::sync::Arc;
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

pub fn is_busy(e: &Error) -> bool {
    e.sqlite_error_code() == Some(ErrorCode::DatabaseBusy)
}

pub fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Opens a file with the default flags. QA_VFS (set for the original only,
/// see part.sh) names the VFS; without it the library's default is used.
/// An attached file gets the VFS of its connection.
pub fn open(path: &str) -> Result<Connection> {
    match std::env::var("QA_VFS") {
        Ok(v) => Connection::open_with_flags_and_vfs(path, OpenFlags::default(), v.as_str()),
        Err(_) => Connection::open(path),
    }
}

/// The file as `x` of a connection whose own database is in memory. For
/// ox-rusqlite it belongs to another instance of the library than `open`'s;
/// for the original it is one more connection.
pub fn attached(path: &str) -> Result<Connection> {
    let c = open(":memory:")?;
    c.busy_timeout(ms(0))?;
    attach(&c, path, "x")?;
    Ok(c)
}

pub fn attach(c: &Connection, path: &str, name: &str) -> Result<()> {
    c.execute_batch(&format!("ATTACH '{path}' AS {name}"))
}

/// A new file with the table t(id, x) of three rows, and no busy timeout.
pub fn create(path: &str) -> Result<Connection> {
    let c = open(path)?;
    c.busy_timeout(ms(0))?;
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

pub fn add_row(c: &Connection) -> String {
    val(c.execute("INSERT INTO t(x) VALUES('n')", []))
}

pub fn batch(c: &Connection, sql: &str) -> String {
    match c.execute_batch(sql) {
        Ok(()) => "ok".to_string(),
        Err(e) => err(&e),
    }
}

/// `n` rows of `size` bytes in one statement.
pub fn many_rows(c: &Connection, n: i64, size: i64) -> Result<()> {
    c.execute_batch(&format!(
        "WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM s WHERE i<{n}) \
         INSERT INTO t(x) SELECT zeroblob({size}) FROM s"
    ))
}

/// The length of a file, or "none".
pub fn len(path: &str) -> String {
    match std::fs::metadata(path) {
        Ok(m) => m.len().to_string(),
        Err(_) => "none".to_string(),
    }
}

pub fn exists(path: &str) -> &'static str {
    if std::path::Path::new(path).exists() {
        "yes"
    } else {
        "no"
    }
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

/// How often the callbacks of a connection ran.
pub struct Watch {
    pub calls: Counter,
    commits: Counter,
    rollbacks: Counter,
    updates: Counter,
}

impl Watch {
    pub fn show(&self) -> String {
        format!(
            "calls={} updates={} commits={} rollbacks={}",
            get(&self.calls),
            get(&self.updates),
            get(&self.commits),
            get(&self.rollbacks)
        )
    }
}

/// Counts the hooks of `c` and the calls of its new function f(), whose value
/// is the number of the call.
pub fn watch(c: &mut Connection) -> Result<Watch> {
    let w = Watch {
        calls: counter(),
        commits: counter(),
        rollbacks: counter(),
        updates: counter(),
    };
    let n = w.calls.clone();
    c.create_scalar_function("f", 0, FunctionFlags::SQLITE_UTF8, move |_| Ok(add(&n)))?;
    let n = w.commits.clone();
    c.commit_hook(Some(move || {
        add(&n);
        false
    }))?;
    let n = w.rollbacks.clone();
    c.rollback_hook(Some(move || {
        add(&n);
    }))?;
    let n = w.updates.clone();
    c.update_hook(Some(move |_: Action, _: &str, _: &str, _: i64| {
        add(&n);
    }))?;
    Ok(w)
}
