//! What the cases have in common.
//!
//! The first process of a case with several processes opens no database: it
//! forks those that do, so that what they inherit is only what the case is
//! about. A forked process has a name; what it says is in the file said-NAME.
use rusqlite::types::Value;
use rusqlite::{Connection, Error, OpenFlags, Result};
use std::ffi::c_int;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;
use std::time::{Duration, Instant};

extern "C" {
    fn fork() -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn getppid() -> c_int;
    fn kill(pid: c_int, signal: c_int) -> c_int;
    fn _exit(code: c_int) -> !;
}

/// Where this process says its answer, if it was forked.
static ANSWER: Mutex<Option<String>> = Mutex::new(None);
/// How long one process waits for another.
const PATIENCE: Duration = Duration::from_secs(20);

fn answer_file() -> Option<String> {
    match ANSWER.lock() {
        Ok(a) => a.clone(),
        Err(_) => None,
    }
}

pub fn is_forked() -> bool {
    answer_file().is_some()
}

/// Forks: 0 in the new process, which is called `name`.
pub fn fork_as(dir: &str, name: &str) -> c_int {
    let pid = unsafe { fork() };
    if pid < 0 {
        broken(&format!("fork {name}: {}", std::io::Error::last_os_error()));
    }
    if pid == 0 {
        if let Ok(mut a) = ANSWER.lock() {
            *a = Some(format!("{dir}/said-{name}"));
        }
    }
    pid
}

/// The end of a forked process, which closes nothing: as a crash leaves it.
pub fn end(text: &str) -> ! {
    if let Some(f) = answer_file() {
        let part = format!("{f}.part");
        let _ = fs::write(&part, text);
        let _ = fs::rename(&part, &f);
    }
    unsafe { _exit(0) }
}

/// Waits until `done`; false when it takes too long.
fn wait_until(done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !done() {
        if start.elapsed() > PATIENCE {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

/// What the process `name` said at its end.
pub fn said(dir: &str, name: &str) -> String {
    let f = format!("{dir}/said-{name}");
    if wait_until(|| exists(&f)) {
        fs::read_to_string(&f).unwrap_or_default()
    } else {
        "no answer in 20 s".to_string()
    }
}

/// Waits for the end of a process that this one forked.
pub fn reap(pid: c_int) {
    let mut status = 0;
    unsafe { waitpid(pid, &mut status, 0) };
}

/// `f` in a process of its own; what it opens is closed before it ends.
pub fn alone(dir: &str, name: &str, f: impl FnOnce() -> String) -> String {
    let pid = fork_as(dir, name);
    if pid == 0 {
        let text = f();
        end(&text);
    }
    let r = said(dir, name);
    // (one that hangs must not live on)
    unsafe { kill(pid, 9) };
    reap(pid);
    r
}

pub fn stop(pid: c_int) {
    unsafe { kill(pid, 9) };
    reap(pid);
}

pub fn flag(dir: &str, name: &str) {
    io("flag", fs::write(format!("{dir}/flag-{name}"), ""));
}

pub fn wait_flag(dir: &str, name: &str) {
    let f = format!("{dir}/flag-{name}");
    if !wait_until(|| exists(&f)) {
        broken(&format!("waited too long for {name}"));
    }
}

/// Waits for the end of the process `parent`, which forked this one.
pub fn wait_orphaned(parent: u32) {
    if !wait_until(|| unsafe { getppid() } != parent as c_int) {
        broken("the parent does not end");
    }
}

pub fn err(e: &Error) -> String {
    match (e.sqlite_error_code(), e.sqlite_extended_error_code()) {
        (Some(c), Some(x)) => format!("err({c:?},{x})"),
        _ => format!("err({e})"),
    }
}

/// Ends the process: the case proves nothing.
pub fn broken(why: &str) -> ! {
    let why = format!("setup {why}");
    if is_forked() {
        end(&why);
    }
    println!("{why}");
    std::process::exit(3)
}

pub fn io<T>(what: &str, r: std::io::Result<T>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => broken(&format!("{what}: {e}")),
    }
}

/// No waiting: a lock that is held is an answer at once.
fn no_wait(r: Result<Connection>) -> Result<Connection> {
    let c = r?;
    c.busy_timeout(Duration::ZERO)?;
    Ok(c)
}

pub fn open(path: &str) -> Result<Connection> {
    no_wait(match std::env::var("QA_VFS") {
        Ok(v) => Connection::open_with_flags_and_vfs(path, OpenFlags::default(), v.as_str()),
        Err(_) => Connection::open_with_flags(path, OpenFlags::default()),
    })
}

/// SQLite's usual VFS on both engines: files that processes share.
pub fn open_unix(path: &str) -> Result<Connection> {
    no_wait(Connection::open_with_flags_and_vfs(
        path,
        OpenFlags::default(),
        "unix",
    ))
}

/// The first value of a query, or its error.
pub fn get(c: &Connection, sql: &str) -> String {
    match c.query_row(sql, [], |r| r.get::<_, Value>(0)) {
        Ok(Value::Integer(i)) => i.to_string(),
        Ok(Value::Text(s)) => s,
        Ok(v) => format!("{v:?}"),
        Err(e) => err(&e),
    }
}

pub fn count(c: &Connection) -> String {
    get(c, "SELECT count(*) FROM t")
}

pub fn check(c: &Connection) -> String {
    get(c, "PRAGMA integrity_check")
}

pub fn sql(c: &Connection, s: &str) -> String {
    match c.execute_batch(s) {
        Ok(()) => "ok".to_string(),
        Err(e) => err(&e),
    }
}

pub fn insert(c: &Connection) -> String {
    match c.execute("INSERT INTO t(x) VALUES (9)", []) {
        Ok(n) => format!("ok{n}"),
        Err(e) => err(&e),
    }
}

pub fn open_and(r: Result<Connection>, f: impl Fn(&Connection) -> String) -> String {
    match r {
        Ok(c) => f(&c),
        Err(e) => format!("open:{}", err(&e)),
    }
}

/// Reads and writes through a new connection.
pub fn read_write(r: Result<Connection>) -> String {
    open_and(r, |c| format!("{},{}", count(c), insert(c)))
}

/// The rows and the state of the file.
pub fn rows_ok(r: Result<Connection>) -> String {
    open_and(r, |c| format!("{},{}", count(c), check(c)))
}

/// A database with the table t(x) and two rows, closed again.
pub fn make(path: &str, wal: bool) -> String {
    open_and(open(path), |c| {
        if wal && get(c, "PRAGMA journal_mode=WAL") != "wal" {
            broken("journal_mode=WAL refused");
        }
        sql(c, "CREATE TABLE t(x); INSERT INTO t VALUES (1), (2);")
    })
}

/// 300 rows of x=1, half a kilobyte each.
pub fn make_big(path: &str, wal: bool) -> String {
    open_and(open(path), |c| {
        sql(c, "PRAGMA page_size=1024");
        if wal && get(c, "PRAGMA journal_mode=WAL") != "wal" {
            broken("journal_mode=WAL refused");
        }
        sql(
            c,
            "CREATE TABLE t(x, p);
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<300)
             INSERT INTO t SELECT 1, printf('%0500d', i) FROM n;",
        )
    })
}

/// The rows and their sum in a database of `make_big`.
pub const BIG: &str = "SELECT count(*) || '/' || sum(x) FROM t";

pub fn exists(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok()
}

pub fn chmod(path: &str, mode: u32) {
    io(
        "chmod",
        fs::set_permissions(path, fs::Permissions::from_mode(mode)),
    );
}

pub fn mkdir(path: &str) {
    io("mkdir", fs::create_dir(path));
}

pub fn rename(from: &str, to: &str) {
    io("rename", fs::rename(from, to));
}

/// An in-memory database with the file attached as x: in ox-sqlite an engine
/// of its own beside the one that has the file as its main database.
pub fn attached(uri: &str) -> Result<Connection> {
    let c = open(":memory:")?;
    c.execute("ATTACH ?1 AS x", [uri])?;
    Ok(c)
}

pub const ATTACHED: &str = "SELECT count(*) FROM x.t";

pub fn is_busy(e: &Error) -> bool {
    e.sqlite_extended_error_code().map(|c| c & 0xff) == Some(5)
}

/// Inserts a row, again as long as the database is locked. `open_new` for
/// each try, if there is no connection yet.
pub fn insert_at_last(open_new: impl Fn() -> Result<Connection>) -> Result<Connection> {
    let start = Instant::now();
    loop {
        let r = open_new().and_then(|c| {
            c.execute("INSERT INTO t(x) VALUES (9)", [])?;
            Ok(c)
        });
        match r {
            Err(e) if is_busy(&e) && start.elapsed() < Duration::from_secs(40) => {
                std::thread::sleep(Duration::from_millis(2));
            }
            r => return r,
        }
    }
}

/// `f` while this process can open only `free` more descriptors.
pub fn with_free_descriptors(free: usize, f: impl FnOnce()) {
    let mut all = Vec::new();
    while let Ok(f) = fs::File::open("/dev/null") {
        all.push(f);
        if all.len() > 5000 {
            broken("no limit on descriptors");
        }
    }
    let left = all.len().saturating_sub(free);
    all.truncate(left);
    f();
}
