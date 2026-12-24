// Several processes read one database file, each through a connection opened
// read-only (nobody writes to the file). Then they are killed while they read.
// For more to look at, COUNTS=FILE has the numbers of one run.
use rusqlite::{Connection, OpenFlags};
use std::collections::BTreeSet;
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const READERS: usize = 8;

fn read_only() -> rusqlite::Result<i64> {
    let db = Connection::open_with_flags("app.db", OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.query_row("SELECT count(*) FROM t", [], |r| r.get(0))
}
fn read_write() -> rusqlite::Result<i64> {
    let db = Connection::open("app.db")?;
    db.query_row("SELECT count(*) FROM t", [], |r| r.get(0))
}
fn say(r: rusqlite::Result<i64>) -> String {
    match r {
        Ok(n) => format!("reads {n} rows"),
        Err(e) => format!("fails: {e}"),
    }
}
fn readers(seconds: &str) -> Vec<Child> {
    let me = std::env::current_exe().unwrap();
    (0..READERS).map(|_| Command::new(&me).arg(seconds).stdout(Stdio::piped()).spawn().unwrap()).collect()
}
fn count(line: String) {
    if let Some(f) = std::env::var_os("COUNTS") {
        writeln!(std::fs::OpenOptions::new().create(true).append(true).open(f).unwrap(), "{line}").unwrap();
    }
}
fn folder() -> Vec<String> {
    let mut v: Vec<_> = std::fs::read_dir(".").unwrap().map(|e| e.unwrap())
        .map(|e| match std::fs::read_link(e.path()) {
            Ok(to) => format!("{} -> {}", e.file_name().to_string_lossy(), to.display()),
            Err(_) => e.file_name().to_string_lossy().into_owned(),
        }).collect();
    v.sort();
    v
}

fn main() {
    if let Some(seconds) = std::env::args().nth(1) {
        // one that reads: opens the file, reads, closes it, and again
        let (end, mut n, mut bad) = (Instant::now() + Duration::from_secs(seconds.parse().unwrap()), 0, vec![]);
        while Instant::now() < end {
            n += 1;
            bad.extend(read_only().err().map(|e| e.to_string()));
        }
        println!("{n}\n{}", bad.join("\n"));
        return;
    }
    let db = Connection::open("app.db").unwrap();
    db.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES (1),(2),(3)").unwrap();
    drop(db);

    let (mut reads, mut failed, mut errors) = (0, 0, BTreeSet::new());
    for c in readers("10") {
        let out = String::from_utf8(c.wait_with_output().unwrap().stdout).unwrap();
        let mut lines = out.lines();
        reads += lines.next().unwrap().parse::<usize>().unwrap();
        for e in lines.filter(|l| !l.is_empty()) {
            failed += 1;
            errors.insert(e.to_owned());
        }
    }
    count(format!("{reads} reads by {READERS} processes, {failed} failed: {errors:?}"));
    println!("{READERS} processes that only read: errors: {errors:?}");
    println!("afterwards: a connection that writes too {}", say(read_write()));

    let (begin, mut round, mut last) = (Instant::now(), 0, String::new());
    while begin.elapsed() < Duration::from_secs(30) {
        round += 1;
        let mut all = readers("10");
        std::thread::sleep(Duration::from_millis(20 + round % 30));
        all.iter_mut().for_each(|c| c.kill().unwrap());
        all.iter_mut().for_each(|c| drop(c.wait().unwrap()));
        let left = folder();
        last = say(read_write());
        if last.starts_with("fails") {
            count(format!("round {round}: left by the killed processes: {left:?}"));
            break;
        }
    }
    count(format!("{round} rounds"));
    println!("after readers were killed: a connection that writes too {last}");
    println!("the same a second later: {}", { std::thread::sleep(Duration::from_secs(1)); say(read_write()) });
    println!("a read-only one: {}", say(read_only()));
    count(format!("in the folder at the end: {:?}", folder()));
}
