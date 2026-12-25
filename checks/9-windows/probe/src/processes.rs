//! Several processes at one file. `probe serve FILE` is a process that does what it is told on stdin
//! and answers each line with one line.
use crate::{did, io, list, sql, why};
use rusqlite::Connection;
use std::{
    fs,
    io::{BufRead, BufReader, Write, stdin},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

/// Another process with FILE open
pub struct Other {
    child: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
}

impl Other {
    pub fn start(exe: &str, file: &Path) -> Other {
        let mut child = Command::new(exe).arg("serve").arg(file).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let to = child.stdin.take();
        let from = BufReader::new(child.stdout.take().unwrap());
        Other { child, to, from }
    }
    pub fn tell(&mut self, line: &str) {
        // (a process that has ended is seen at its answer)
        let _ = writeln!(self.to.as_mut().unwrap(), "{line}");
    }
    pub fn answer(&mut self) -> String {
        let mut line = String::new();
        self.from.read_line(&mut line).unwrap();
        if line.is_empty() { "WRONG: the process ended".into() } else { line.trim_end().into() }
    }
    pub fn ask(&mut self, line: &str) -> String {
        self.tell(line);
        self.answer()
    }
    pub fn must(&mut self, line: &str) {
        assert_eq!(self.ask(line), "ok", "{line}");
    }
    /// It closes its connection and ends
    pub fn end(mut self) {
        self.to = None;
        self.child.wait().unwrap();
    }
    pub fn kill(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

/// The other process: `timeout MS`, `write N`, `read N`, or one SQL statement
pub fn serve(file: &str) {
    let shared = format!("file:{}?vfs=unix", file.replace('\\', "/"));
    let c = match Connection::open(if cfg!(feature = "unix") { &shared } else { file }) {
        Ok(c) => c,
        Err(e) => {
            let answer = format!("open: {}", why(e));
            return stdin().lines().for_each(|_| println!("{answer}"));
        }
    };
    c.busy_timeout(Duration::from_secs(1)).unwrap();
    for line in stdin().lines() {
        let line = line.unwrap();
        let answer = match line.split_once(' ') {
            Some(("timeout", ms)) => did(c.busy_timeout(Duration::from_millis(ms.parse().unwrap()))),
            Some(("write", n)) => write(&c, n.parse().unwrap()),
            Some(("read", n)) => read(&c, n.parse().unwrap()),
            _ => sql(&c, &line),
        };
        println!("{answer}");
    }
}

/// N transactions that each write to two tables
fn write(c: &Connection, n: i64) -> String {
    for i in 1..=n {
        if let Err(e) = c.execute_batch(&format!("BEGIN IMMEDIATE; INSERT INTO t VALUES ({i}); INSERT INTO u VALUES ({i}); COMMIT")) {
            return why(e);
        }
    }
    "ok".into()
}

/// Reads until there are N rows. Each read must see whole transactions, and never less than before.
fn read(c: &Connection, n: i64) -> String {
    let start = Instant::now();
    let (mut last, mut reads) = (0, 0);
    while last < n {
        let seen = c.query_row("SELECT (SELECT count(*) FROM t), (SELECT count(*) FROM u)", [], |r| Ok((r.get(0)?, r.get(1)?)));
        let (t, u): (i64, i64) = match seen {
            Ok(seen) => seen,
            Err(e) => return why(e),
        };
        if t != u || t < last {
            return format!("WRONG: {t} rows and {u}, before that {last}");
        }
        if start.elapsed().as_secs() > 30 {
            return "WRONG: never saw the last row".into();
        }
        last = t;
        reads += 1;
    }
    eprintln!("{reads} reads");
    "ok, whole transactions only, up to the last".into()
}

pub fn run(case: &str, dir: &Path, writer: &str, reader: &str) -> bool {
    let file = dir.join("a.db");
    let mut a = Other::start(writer, &file);
    match case {
        // one after the other, each ends before the next begins
        "turns" => {
            println!("a makes it: {}, {}", a.ask("CREATE TABLE t(i)"), a.ask("INSERT INTO t VALUES (1)"));
            a.end();
            for exe in [reader, writer, reader] {
                let mut b = Other::start(exe, &file);
                println!("the next: {}, {}", b.ask("INSERT INTO t SELECT count(*) + 1 FROM t"), b.ask("SELECT group_concat(i) FROM t"));
                b.end();
            }
        }
        // a process waits until another one has closed the file
        "wait_for_close" => {
            println!("a: {}, {}", a.ask("CREATE TABLE t(i)"), a.ask("BEGIN IMMEDIATE"));
            let mut b = Other::start(reader, &file);
            println!("b waits at most 8 s: {}", b.ask("timeout 8000"));
            b.tell("INSERT INTO t VALUES (2)");
            std::thread::sleep(Duration::from_millis(700));
            println!("a commits: {}, {}", a.ask("INSERT INTO t VALUES (1)"), a.ask("COMMIT"));
            a.end();
            println!("b writes: {}, sees {}", b.answer(), b.ask("SELECT group_concat(i) FROM t"));
            b.end();
        }
        // two readers in other processes while one writes
        "read_and_write" => {
            println!("a makes it: {}, {}, {}", a.ask("PRAGMA journal_mode=WAL"), a.ask("CREATE TABLE t(i)"), a.ask("CREATE TABLE u(i)"));
            let mut readers = [Other::start(reader, &file), Other::start(reader, &file)];
            for r in &mut readers {
                println!("a reader begins: {}", r.ask("SELECT count(*) FROM t"));
                r.tell("read 500");
            }
            println!("500 transactions: {}", a.ask("write 500"));
            for r in &mut readers {
                println!("a reader: {}", r.answer());
            }
            println!("after it: {}, {}", a.ask("SELECT count(*), sum(i) FROM t"), a.ask("PRAGMA integrity_check"));
            for r in readers {
                r.end();
            }
            a.end();
            println!("files after closing: {}", list(dir));
        }
        // a file that another process has open, and is writing to
        "busy" => {
            println!("a makes it: {}, {}", a.ask("CREATE TABLE t(i)"), a.ask("INSERT INTO t VALUES (1)"));
            let mut b = Other::start(reader, &file);
            println!("b reads and writes while a does nothing: {}, {}", b.ask("SELECT count(*) FROM t"), b.ask("INSERT INTO t VALUES (2)"));
            println!("a begins to write: {}, {}", a.ask("BEGIN IMMEDIATE"), a.ask("INSERT INTO t VALUES (3)"));
            println!("b reads beside it: {}", b.ask("SELECT count(*) FROM t"));
            println!("b waits 500 ms: {}", b.ask("timeout 500"));
            let start = Instant::now();
            println!("b writes: {}", b.ask("INSERT INTO t VALUES (4)"));
            println!("it waited: {}", if start.elapsed().as_millis() >= 490 { "yes" } else { "no" });
            println!("b waits 8 s: {}", b.ask("timeout 8000"));
            b.tell("INSERT INTO t VALUES (4)");
            std::thread::sleep(Duration::from_millis(500));
            println!("a commits and stays: {}", a.ask("COMMIT"));
            println!("b writes: {}", b.answer());
            println!("both see: {}, {}", a.ask("SELECT group_concat(i) FROM t"), b.ask("SELECT group_concat(i) FROM t"));
            a.end();
            b.end();
        }
        // copying a file that is open, as a backup program does
        "copy" => {
            println!("a makes it: {}, {}", a.ask("CREATE TABLE t(i)"), a.ask("INSERT INTO t VALUES (1)"));
            let copied = io(fs::copy(&file, dir.join("b.db")));
            println!("copy: {copied}");
            if copied == "ok" {
                println!("rows in it: {}", Connection::open(dir.join("b.db")).map_or_else(why, |c| sql(&c, "SELECT count(*) FROM t")));
            }
            a.end();
        }
        _ => {
            a.end();
            return false;
        }
    }
    true
}
