#![allow(dead_code)]
use rusqlite::{Connection, Error, OpenFlags, Result};
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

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

/// Spawns python3 to hold `n` fcntl F_WRLCK locks on files in `lock_dir`.
/// Prints READY\n once all locks are acquired; exits when stdin closes.
pub fn spawn_fcntl_holder(lock_dir: &Path, count: usize, churn: bool) -> Child {
    let script = if churn {
        r#"
import fcntl, os, sys
d, n = sys.argv[1], int(sys.argv[2])
fds = []
for i in range(n):
    f = open(os.path.join(d, f"l{i}"), "a+")
    fcntl.lockf(f, fcntl.LOCK_EX)
    fds.append(f)
sys.stdout.write("READY\n")
sys.stdout.flush()
import select
while not select.select([sys.stdin], [], [], 0)[0]:
    for f in fds[:20]:
        fcntl.lockf(f, fcntl.LOCK_UN)
        fcntl.lockf(f, fcntl.LOCK_EX)
"#
    } else {
        r#"
import fcntl, os, sys
d, n = sys.argv[1], int(sys.argv[2])
fds = []
for i in range(n):
    f = open(os.path.join(d, f"l{i}"), "a+")
    fcntl.lockf(f, fcntl.LOCK_EX)
    fds.append(f)
sys.stdout.write("READY\n")
sys.stdout.flush()
sys.stdin.read()
"#
    };
    let mut c = Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(lock_dir)
        .arg(count.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn python3 fcntl holder");
    wait_ready(&mut c);
    c
}
