//! What the cases have in common.
use rusqlite::types::Value;
use rusqlite::{Connection, Error, OpenFlags, Result};
use std::fs;
use std::os::unix::fs::PermissionsExt;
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

/// Ends the probe: the case proves nothing.
pub fn broken(why: &str) -> ! {
    println!("setup {why}");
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

pub fn open_flags(path: &str, flags: OpenFlags) -> Result<Connection> {
    no_wait(match std::env::var("QA_VFS") {
        Ok(v) => Connection::open_with_flags_and_vfs(path, flags, v.as_str()),
        Err(_) => Connection::open_with_flags(path, flags),
    })
}

pub fn open(path: &str) -> Result<Connection> {
    open_flags(path, OpenFlags::default())
}

pub fn open_read_only(path: &str) -> Result<Connection> {
    open_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

pub fn open_uri(path: &str, parameters: &str) -> Result<Connection> {
    open(&format!("file:{path}?{parameters}"))
}

/// The same VFS on both engines.
pub fn open_vfs(path: &str, vfs: &str) -> Result<Connection> {
    no_wait(Connection::open_with_flags_and_vfs(
        path,
        OpenFlags::default(),
        vfs,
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
    match c.execute("INSERT INTO t VALUES (9)", []) {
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

/// A database with the table t(x) and two rows, closed again.
pub fn make(path: &str) -> Result<()> {
    open(path)?.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1), (2);")
}

pub fn make_wal(path: &str) -> Result<()> {
    let c = open(path)?;
    if get(&c, "PRAGMA journal_mode=WAL") != "wal" {
        broken("journal_mode=WAL refused");
    }
    c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1), (2);")
}

/// 300 rows of x=1, half a kilobyte each.
pub fn make_big(path: &str) -> Result<()> {
    open(path)?.execute_batch(
        "PRAGMA page_size=1024; CREATE TABLE t(x, p);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<300)
         INSERT INTO t SELECT 1, printf('%0500d', i) FROM n;",
    )
}

/// The rows and their sum in a database of `make_big`.
pub const BIG: &str = "SELECT count(*) || '/' || sum(x) FROM t";
/// A transaction larger than the page cache, so that some of it is in the file.
pub const SPILL: &str = "PRAGMA cache_size=10; BEGIN; UPDATE t SET x=0;";

pub fn chmod(path: &str, mode: u32) {
    io(
        "chmod",
        fs::set_permissions(path, fs::Permissions::from_mode(mode)),
    );
}

/// Takes the right to write a file; as root that has no effect.
pub fn deny_writing(path: &str) {
    chmod(path, 0o444);
    if fs::OpenOptions::new().write(true).open(path).is_ok() {
        broken("this user may write a file of mode 0444 (root?)");
    }
}

/// Takes the right to make and remove files in a directory.
pub fn deny_writing_dir(path: &str) {
    chmod(path, 0o555);
    if fs::File::create(format!("{path}/probe")).is_ok() {
        broken("this user may write a directory of mode 0555 (root?)");
    }
}

/// The names in a directory, in order, each with what `f` says of it. The
/// random part of a super-journal's name is left out.
fn list(dir: &str, f: impl Fn(&fs::Metadata) -> String) -> String {
    let mut v: Vec<String> = io("read_dir", fs::read_dir(dir))
        .map(|e| {
            let e = io("read_dir", e);
            let mut n = e.file_name().to_string_lossy().into_owned();
            if let Some(i) = n.find("-mj") {
                n.truncate(i + 3);
            }
            let m = io("stat", fs::symlink_metadata(e.path()));
            n + &f(&m)
        })
        .collect();
    v.sort();
    format!("[{}]", v.join(","))
}

pub fn names(dir: &str) -> String {
    list(dir, |_| String::new())
}

pub fn sizes(dir: &str) -> String {
    list(dir, |m| format!(":{}", m.len()))
}

pub fn modes(dir: &str) -> String {
    list(dir, |m| format!(":{:o}", m.permissions().mode() & 0o7777))
}

pub fn exists(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok()
}

pub fn size(path: &str) -> u64 {
    io("stat", fs::metadata(path)).len()
}

pub fn mkdir(path: &str) {
    io("mkdir", fs::create_dir(path));
}

pub fn copy(from: &str, to: &str) {
    io("copy", fs::copy(from, to));
}

/// The descriptors this process has open.
pub fn descriptors() -> i64 {
    // (one of them is the listing's own)
    io("/proc/self/fd", fs::read_dir("/proc/self/fd")).count() as i64 - 1
}

/// The directories that hold SQLite's open temporary files (which have no
/// name any more, but /proc knows it).
pub fn temp_directories() -> String {
    let mut v: Vec<String> = io("/proc/self/fd", fs::read_dir("/proc/self/fd"))
        .filter_map(|e| fs::read_link(e.ok()?.path()).ok())
        .filter_map(|p| {
            let p = p.to_string_lossy().into_owned();
            let at = p.find("/etilqs_")?;
            Some(p[..at].to_string())
        })
        .collect();
    v.sort();
    v.dedup();
    format!("[{}]", v.join(","))
}

/// Fills temporary tables until they are in a file.
pub const TEMP_FILE: &str = "PRAGMA temp_store=FILE; PRAGMA temp.cache_size=5;
    BEGIN; CREATE TEMP TABLE big(p);
    WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2000)
    INSERT INTO big SELECT printf('%0500d', i) FROM n; COMMIT;";

/// This program again as another process. `what` is `insert`, `read`, `run:SQL`
/// or `crash:SQL`; after each of them the process ends without closing. `vfs`
/// is a VFS, or "-" for the engine's own.
pub fn child(what: &str, path: &str, vfs: &str) -> String {
    let exe = io("current_exe", std::env::current_exe());
    let out = std::process::Command::new(exe)
        .args(["child", path, what, vfs])
        .output();
    let out = io("child", out);
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        text
    } else {
        format!("{text} child {}", out.status)
    }
}

pub fn child_main(path: &str, what: &str, vfs: &str) -> String {
    let c = if vfs == "-" {
        open(path)
    } else {
        open_vfs(path, vfs)
    };
    let c = match c {
        Ok(c) => c,
        Err(e) => return format!("open:{}", err(&e)),
    };
    let said = match what.split_once(':') {
        Some(("run", s)) => {
            let r = sql(&c, s);
            drop(c);
            return r;
        }
        Some((_, s)) => sql(&c, s),
        None if what == "insert" => insert(&c),
        None => count(&c),
    };
    if what.starts_with("crash:") {
        std::mem::forget(c);
    }
    said
}

/// `sub` with h.db and its journal as a crash in the middle of a transaction
/// leaves them: 300 rows of 1, some of them 0 in the file.
pub fn make_hot(dir: &str, sub: &str) -> Result<String> {
    let live = format!("{dir}/{sub}-live.db");
    make_big(&live)?;
    let c = open(&live)?;
    c.execute_batch(SPILL)?;
    mkdir(&format!("{dir}/{sub}"));
    let hot = format!("{dir}/{sub}/h.db");
    copy(&live, &hot);
    copy(&format!("{live}-journal"), &format!("{hot}-journal"));
    let raw = open_uri(&hot, "immutable=1")?;
    if get(&raw, "SELECT min(x) FROM t") != "0" {
        broken("the copied file has nothing of the transaction");
    }
    Ok(hot)
}

/// Ends a journal as SQLite does in a transaction over several files: with the
/// name of the super-journal.
pub fn name_super_journal(journal: &str, name: &str) {
    let mut b = io("read", fs::read(journal));
    b.extend(((1u32 << 30) / 1024 + 1).to_be_bytes());
    b.extend(name.as_bytes());
    b.extend((name.len() as u32).to_be_bytes());
    let sum: u32 = name.bytes().map(u32::from).sum();
    b.extend(sum.to_be_bytes());
    b.extend([0xd9u8, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]);
    io("write", fs::write(journal, b));
}

/// A WAL database with four rows, two of them only in the WAL, as a crash
/// leaves it (without -shm), in `sub`.
pub fn make_crashed_wal(dir: &str, sub: &str) -> Result<String> {
    let live = format!("{dir}/{sub}-live.db");
    make_wal(&live)?;
    let c = open(&live)?;
    c.execute_batch("INSERT INTO t VALUES (3), (4)")?;
    mkdir(&format!("{dir}/{sub}"));
    let p = format!("{dir}/{sub}/w.db");
    copy(&live, &p);
    copy(&format!("{live}-wal"), &format!("{p}-wal"));
    Ok(p)
}

/// An in-memory database with the file attached as x: in ox-sqlite an engine
/// of its own beside the one that has the file as its main database.
pub fn attached(uri: &str) -> Result<Connection> {
    let c = open(":memory:")?;
    c.execute("ATTACH ?1 AS x", [uri])?;
    Ok(c)
}
