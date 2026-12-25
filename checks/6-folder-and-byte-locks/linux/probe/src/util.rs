#![allow(dead_code)]
use rusqlite::{Connection, Error, OpenFlags, Result};
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs as unix_fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

pub const ROWS_500: &str = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<500)";

pub fn err_code(e: &Error) -> String {
    match e.sqlite_extended_error_code() {
        Some(c) => format!("err({c})"),
        None => format!("err({e})"),
    }
}

pub fn say<T: std::fmt::Display>(r: Result<T>) -> String {
    match r {
        Ok(v) => v.to_string(),
        Err(e) => err_code(&e),
    }
}

pub fn say_ok(r: Result<()>) -> String {
    match r {
        Ok(()) => "ok".to_string(),
        Err(e) => err_code(&e),
    }
}

pub fn int(c: &Connection, sql: &str) -> Result<i64> {
    c.query_row(sql, [], |r| r.get(0))
}

pub fn text(c: &Connection, sql: &str) -> Result<String> {
    c.query_row(sql, [], |r| r.get(0))
}

pub fn integrity(c: &Connection) -> String {
    say(text(c, "PRAGMA integrity_check"))
}

pub fn open_unix(p: &Path) -> Result<Connection> {
    Connection::open_with_flags_and_vfs(p, OpenFlags::default(), "unix")
}

pub fn open_ro(p: &Path) -> Result<Connection> {
    Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

pub fn open_ro_unix(p: &Path) -> Result<Connection> {
    Connection::open_with_flags_and_vfs(p, OpenFlags::SQLITE_OPEN_READ_ONLY, "unix")
}

pub fn exists_any(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

pub fn beside(db: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{suffix}", db.display()))
}

pub fn fill_table(db: &Path, tag: &str, n: i64) -> Result<()> {
    let c = Connection::open(db)?;
    c.execute_batch(&format!(
        "DROP TABLE IF EXISTS t;
         CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT, b BLOB);
         BEGIN;
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<={n})
         INSERT INTO t SELECT i, '{tag}', zeroblob(900) FROM n;
         COMMIT;"
    ))?;
    Ok(())
}

pub fn shell(db: &Path, sql: &str) -> String {
    let bin = env::var("ORIG_SQLITE3").expect("ORIG_SQLITE3");
    let o = Command::new(bin)
        .arg("-batch")
        .arg(db)
        .arg(sql)
        .output()
        .expect("run ORIG_SQLITE3");
    let out = String::from_utf8_lossy(&o.stdout).trim().replace('\n', " ");
    let err = String::from_utf8_lossy(&o.stderr).trim().replace('\n', " ");
    if o.status.success() {
        if out.is_empty() { "ok".into() } else { out }
    } else {
        format!("exit={}:{err}", o.status.code().unwrap_or(-1))
    }
}

pub fn bin_var(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| env::current_exe().unwrap().display().to_string())
}

pub fn spawn_role(bin: &str, role: &str, args: &[&str]) -> Child {
    let mut cmd = Command::new(bin);
    cmd.arg("child").arg(role);
    for a in args {
        cmd.arg(a);
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("spawn child")
}

pub fn wait_ready(c: &mut Child) {
    let mut buf = [0u8; 6];
    c.stdout.as_mut().unwrap().read_exact(&mut buf).expect("read READY");
    assert_eq!(&buf, b"READY\n");
}

pub fn kill_and_wait(mut c: Child) {
    let _ = c.kill();
    let _ = c.wait();
}

pub fn read_line(c: &mut Child) -> String {
    let mut line = String::new();
    let mut br = BufReader::new(c.stdout.as_mut().unwrap());
    br.read_line(&mut line).expect("read child line");
    line.trim().to_string()
}

pub fn send_line(c: &mut Child, s: &str) {
    let stdin = c.stdin.as_mut().unwrap();
    writeln!(stdin, "{s}").expect("write child stdin");
    stdin.flush().ok();
}

/// Converts a spilled crash state (regular `-journal` on orig, or `-journal/`
/// folder on ox) into the 0.2.23..0.2.26 symlink+`-journal-ox` state on ox,
/// leaving orig's regular `-journal` file untouched.
pub fn make_0223_hot_state(db: &Path) {
    let jrn = beside(db, "-journal");
    if fs::symlink_metadata(&jrn).is_ok_and(|m| m.is_dir()) {
        let mut entries: Vec<_> = fs::read_dir(&jrn)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(entries.len(), 1, "expected 1 journal in folder");
        let inner = entries.pop().unwrap();
        let ox_jrn = beside(db, "-journal-ox");
        fs::rename(&inner, &ox_jrn).unwrap();
        fs::remove_dir(&jrn).unwrap();
        unix_fs::symlink("././.", &jrn).unwrap();
    }
}

/// Converts an idle/exited crash state into 0.2.23..0.2.26 empty `././.`
/// symlink on ox (removing the folder), and leaves nothing on orig.
pub fn make_0223_empty_state(db: &Path) {
    let jrn = beside(db, "-journal");
    if fs::symlink_metadata(&jrn).is_ok_and(|m| m.is_dir()) {
        fs::remove_dir_all(&jrn).unwrap();
        unix_fs::symlink("././.", &jrn).unwrap();
    }
}

pub fn run_3line_doc_snippet(dir: &Path, db_name: &str) {
    let script = format!(
        "rmdir {db_name}-journal 2>/dev/null || true\n\
         mv {db_name}-journal/* {db_name}-hot 2>/dev/null && rm -d {db_name}-journal && mv {db_name}-hot {db_name}-journal || true\n\
         rmdir \"$(readlink {db_name}-journal 2>/dev/null)\" 2>/dev/null && rm {db_name}-journal 2>/dev/null || true"
    );
    let st = Command::new("sh")
        .arg("-c")
        .arg(&script)
        .current_dir(dir)
        .status()
        .expect("run 3-line snippet");
    assert!(st.success());
}

pub fn zero_busy(c: &Connection) {
    c.busy_timeout(Duration::ZERO).unwrap();
}

pub fn wait_busy(c: &Connection, ms: u64) {
    c.busy_timeout(Duration::from_millis(ms)).unwrap();
}
