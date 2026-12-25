//! What a program with a database file meets on Linux beside other programs,
//! after a kill, and with other names of the file: one case for each run,
//! `probe CASE` in an empty folder. A case prints what the program sees; it is
//! the same program with rusqlite and with ox-rusqlite. $ORIG_SQLITE3 is
//! SQLite's own shell, the "other program".
//!
//! Children are this program again: `probe child ROLE FILE`.
use rusqlite::{Connection, OpenFlags, Result};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, thread::sleep};

extern "C" {
    fn fork() -> i32;
    fn getppid() -> i32;
}

const ROWS: &str = "WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<500)";

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
fn read_only(db: &str) -> Connection {
    Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}
fn number(c: &Connection, sql: &str) -> Result<i64> {
    c.query_row(sql, [], |r| r.get(0))
}
fn say<T: std::fmt::Display>(r: Result<T>) -> String {
    r.map_or_else(|e| format!("error: {e}"), |v| v.to_string())
}
/// The other program: what it prints, or its error.
fn shell(db: &str, sql: &str) -> String {
    let o = Command::new(env::var("ORIG_SQLITE3").unwrap()).args(["-batch", db, sql]).output().unwrap();
    let all = [o.stdout, o.stderr].concat();
    let text = String::from_utf8_lossy(&all).trim().replace('\n', " ");
    if text.is_empty() { "ok".to_owned() } else { text }
}
fn there(p: &str) -> bool {
    fs::symlink_metadata(p).is_ok()
}
fn child(role: &str, db: &str) -> Child {
    Command::new(env::current_exe().unwrap()).args(["child", role, db])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap()
}
/// A child that has said that it is ready.
fn ready(role: &str, db: &str) -> Child {
    let mut c = child(role, db);
    let mut byte = [0; 6];
    c.stdout.as_mut().unwrap().read_exact(&mut byte).unwrap();
    assert_eq!(&byte, b"READY\n");
    c
}
fn killed(mut c: Child) {
    c.kill().unwrap();
    c.wait().unwrap();
}
/// A table with 500 rows of about 900 bytes, all with the text `v`.
fn fill(db: &str, v: &str) {
    let c = Connection::open(db).unwrap();
    c.execute_batch(&format!(
        "DROP TABLE IF EXISTS t; CREATE TABLE t(id INTEGER PRIMARY KEY, v, b); BEGIN; {ROWS} INSERT INTO t SELECT i, '{v}', zeroblob(900) FROM n; COMMIT"
    )).unwrap();
}
fn integrity(c: &Connection) -> String {
    say(c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)))
}
fn how_many(c: &Connection, v: &str) -> String {
    say(number(c, &format!("SELECT count(*) FROM t WHERE v='{v}'")))
}

fn role(role: &str, db: &str) {
    let mut c = match role {
        "adds-rows" | "adds-rows-waits" => Connection::open_with_flags_and_vfs(db, OpenFlags::default(), "unix").unwrap(),
        "poll" | "reads-in-turns" | "read" | "two-steps" => read_only(db),
        _ => Connection::open(db).unwrap(),
    };
    match role {
        // in the middle of a transaction that has already written to the file
        "updates" => c.execute_batch("PRAGMA cache_size=10; BEGIN; UPDATE t SET v='never committed', b=zeroblob(901)").unwrap(),
        // in the first transaction of a new file
        "creates" => c.execute_batch("PRAGMA synchronous=OFF; BEGIN; CREATE TABLE mine(x); INSERT INTO mine VALUES (1)").unwrap(),
        "exits" => {
            println!("rows: {}", say(number(&c, "SELECT count(*) FROM t")));
            std::process::exit(0); // (the connection is not dropped, as one in a static)
        }
        "read" | "open-and-read" => return println!("{}", say(number(&c, "SELECT count(*) FROM t"))),
        "poll" => {
            let begin = Instant::now();
            let time = env::var("POLL_MS").map_or(10_000, |v| v.parse().unwrap());
            while begin.elapsed() < ms(time) {
                let _ = number(&c, "SELECT count(*) FROM t");
            }
            return;
        }
        // reads for 300 ms, again and again, for 9 s
        "reads-in-turns" => {
            let begin = Instant::now();
            while begin.elapsed() < Duration::from_secs(9) {
                let t = c.transaction().unwrap();
                let _ = number(&t, "SELECT count(*) FROM t");
                sleep(ms(300));
                let _ = t.commit();
            }
            return;
        }
        // forks, closes its connection and ends; the child goes on with its copy
        // of it: it reads in a transaction and, when it is told to, writes
        "daemon" => {
            number(&c, "SELECT count(*) FROM t").unwrap();
            let parent = std::process::id() as i32;
            if unsafe { fork() } != 0 { return }
            while unsafe { getppid() } == parent { sleep(ms(5)) }
            let begun = say(c.execute_batch("BEGIN").map(|_| "ok"));
            println!("begin: {begun}; reads rows: {}", say(number(&c, "SELECT count(*) FROM t")));
            std::io::stdin().read_line(&mut String::new()).unwrap();
            let done = say(c.execute("INSERT INTO t VALUES (2000, 'daemon', NULL)", []));
            println!("insert: {done}; commit: {}", say(c.execute_batch("COMMIT").map(|_| "ok")));
            drop(c);
            println!("DONE");
            return;
        }
        // reads once (adds-rows: without a busy timeout) and, when it is told
        // to, commits three rows; it ends with its connection open, as one in a
        // static
        "adds-rows" | "adds-rows-waits" => {
            if role == "adds-rows" { c.busy_timeout(Duration::ZERO).unwrap() }
            println!("READY");
            eprintln!("NOTE first read: {}", say(number(&c, "SELECT count(*) FROM t")));
            println!("READ");
            std::io::stdin().read_line(&mut String::new()).unwrap();
            let done: Vec<_> = (1000..1003).map(|i| say(c.execute("INSERT INTO t VALUES (?1, 'new', NULL)", [i]))).collect();
            println!("three inserts: {}; this program has rows: {}", done.join(", "), say(number(&c, "SELECT count(*) FROM t")));
            std::io::stdin().read_line(&mut String::new()).unwrap();
            std::process::exit(0);
        }
        // begins to read, and ends it when it is told to
        "two-steps" => {
            let t = c.transaction().unwrap();
            number(&t, "SELECT count(*) FROM t").unwrap();
            println!("READY");
            std::io::stdin().read_line(&mut String::new()).unwrap();
            t.commit().unwrap();
            println!("DONE");
            std::io::stdin().read_line(&mut String::new()).unwrap();
            return;
        }
        _ => panic!("role {role}"),
    }
    println!("READY");
    sleep(Duration::from_secs(100));
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args[1] == "child" {
        return role(&args[2], &args[3]);
    }
    let db = "app.db";
    match args[1].as_str() {
        // The process is killed in a transaction. The user puts a backup in the
        // place of the file and removes what SQLite left beside it.
        "backup-restored-after-kill" => {
            fill(db, "monday");
            fs::copy(db, "backup.db").unwrap();
            fill(db, "sunday");
            killed(ready("updates", db));
            for end in ["", "-journal", "-wal", "-shm"] {
                let _ = fs::remove_file(format!("{db}{end}"));
            }
            fs::copy("backup.db", db).unwrap();
            let c = Connection::open(db).unwrap();
            println!("the backup has 500 rows of monday; in the file: monday {}, sunday {}", how_many(&c, "monday"), how_many(&c, "sunday"));
            println!("integrity_check: {}", if integrity(&c) == "ok" { "ok" } else { "the file is damaged" });
            drop(c);
            println!("the file is the backup: {}", fs::read(db).unwrap() == fs::read("backup.db").unwrap());
        }
        // Killed in the first transaction of a new file, which is then used by
        // another program, and by this one again.
        "killed-while-new" => {
            killed(ready("creates", db));
            println!("the other program: {}", shell(db, "CREATE TABLE t(a); INSERT INTO t VALUES (1),(2); SELECT count(*) FROM t"));
            println!("this program: {}", say(Connection::open(db).and_then(|c| number(&c, "SELECT count(*) FROM t"))));
            println!("the other program: {}", shell(db, "SELECT count(*) FROM t"));
        }
        // The file and its journal get another name after a kill.
        "moved-with-journal-after-kill" => {
            fill(db, "committed");
            killed(ready("updates", db));
            fs::rename(db, "moved.db").unwrap();
            fs::rename("app.db-journal", "moved.db-journal").unwrap();
            let c = Connection::open("moved.db").unwrap();
            println!("committed {}, never committed {}", how_many(&c, "committed"), how_many(&c, "never committed"));
        }
        // Two programs make their tables in a new file at the same time.
        "new-file-two-programs" => {
            let c = Connection::open(db).unwrap();
            c.execute_batch("BEGIN; CREATE TABLE mine(x); INSERT INTO mine VALUES (1)").unwrap();
            let other = shell(db, "CREATE TABLE theirs(x); INSERT INTO theirs VALUES (1); SELECT 'committed'");
            let mine = c.execute_batch("COMMIT").map(|()| "ok");
            drop(c);
            let theirs = shell(db, "SELECT count(*) FROM theirs");
            println!("the COMMIT: {}", say(mine));
            println!("the other program was told that its rows are committed: {}", other == "committed");
            println!("and they are there: {}", theirs == "1");
            println!("a commit was lost: {}", other == "committed" && theirs != "1");
        }
        // The same with a file that was only looked at while it was empty.
        "empty-file-read-first" => {
            let c = Connection::open(db).unwrap();
            println!("user_version {}", say(number(&c, "PRAGMA user_version")));
            println!("the other program: {}", shell(db, "CREATE TABLE t(a); INSERT INTO t VALUES (0); SELECT 'committed'"));
            c.execute_batch("BEGIN").unwrap();
            println!("this program reads in a transaction: {}", say(number(&c, "SELECT count(*) FROM t")));
            let other = shell(db, &format!("{ROWS} INSERT INTO t SELECT i FROM n; SELECT 'committed'"));
            println!("the other program was told that 500 rows are committed meanwhile: {}", other == "committed");
            println!("INSERT: {}", say(c.execute("INSERT INTO t VALUES (-1)", [])));
            println!("COMMIT: {}", say(c.execute_batch("COMMIT").map(|()| "ok")));
            drop(c);
            let n = shell(db, "SELECT count(*) FROM t");
            println!("a commit was lost: {}", other == "committed" && n != "502" && n != "501");
            println!("integrity_check: {}", shell(db, "PRAGMA integrity_check"));
        }
        // After a kill, programs that may only read try to: what is left must
        // still be repaired by the next one that may write. (rounds: a race)
        "killed-then-readers" => {
            env::set_var("POLL_MS", "30");
            let (mut lost, mut left) = (0, String::new());
            for _ in 0..100 {
                for end in ["", "-journal", "-journal-ox"] {
                    let _ = fs::remove_file(format!("{db}{end}"));
                }
                fill(db, "committed");
                killed(ready("updates", db));
                let all: Vec<_> = (0..2).map(|_| child("poll", db)).collect();
                all.into_iter().for_each(|mut c| drop(c.wait()));
                let c = Connection::open(db).unwrap();
                let good = how_many(&c, "committed");
                if good != "500" {
                    lost += 1;
                    left = format!(", at the last one committed {good}, never committed {}", how_many(&c, "never committed"));
                }
            }
            println!("after 100 kills, committed rows were lost: {}", lost > 0);
            eprintln!("NOTE lost after {lost} of 100 kills{left}");
        }
        // A program that writes with SQLite's own library, while this one's
        // read-only connections read. (many tries: a race)
        "readers-beside-other-writer" => {
            Connection::open(db).unwrap().execute_batch("CREATE TABLE t(x INTEGER PRIMARY KEY, v)").unwrap();
            env::set_var("POLL_MS", "41000");
            let readers: Vec<_> = (0..2).map(|_| child("poll", db)).collect();
            let (begin, mut i, mut committed) = (Instant::now(), 0, vec![]);
            while begin.elapsed() < Duration::from_secs(40) {
                i += 1;
                // (a row counts when another transaction has read it back)
                let said = shell(db, &format!("INSERT INTO t VALUES ({i}, 0); SELECT 'has ' || x FROM t WHERE x={i}"));
                if said == format!("has {i}") { committed.push(i) }
            }
            readers.into_iter().for_each(|mut r| drop(r.wait()));
            let c = Connection::open(db).unwrap();
            let lost = committed.iter().filter(|i| number(&c, &format!("SELECT x FROM t WHERE x={i}")).is_err()).count();
            println!("the other program committed rows: {}; some of them are gone: {}", !committed.is_empty(), lost > 0);
            println!("integrity_check: {}", integrity(&c));
            eprintln!("NOTE committed {} of {i}, gone {lost}", committed.len());
        }
        // A database in WAL mode is open in SQLite's shell when this program
        // opens it with vfs=unix and reads. The shell ends, which removes the
        // log if it is the last to have the database. Then three commits.
        "other-closes-wal" | "other-closes-wal-while-waiting" => {
            fill(db, "a");
            Connection::open(db).unwrap().pragma_update(None, "journal_mode", "wal").unwrap();
            let mut other = Command::new(env::var("ORIG_SQLITE3").unwrap()).args(["-batch", db])
                .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            let mut to = other.stdin.take().unwrap();
            writeln!(to, "SELECT count(*) FROM t;").unwrap();
            other.stdout.as_mut().unwrap().read_exact(&mut [0; 4]).unwrap(); // ("500\n")
            let waits = args[1].ends_with("waiting");
            let mut c = child(if waits { "adds-rows-waits" } else { "adds-rows" }, db);
            let mut said = BufReader::new(c.stdout.take().unwrap()).lines().map(|l| l.unwrap());
            assert_eq!(said.next().unwrap(), "READY");
            if waits { sleep(ms(1000)) } else { assert_eq!(said.next().unwrap(), "READ") }
            drop(to);
            assert!(other.wait().unwrap().success());
            if waits { assert_eq!(said.next().unwrap(), "READ") }
            let mut go = c.stdin.take().unwrap();
            writeln!(go).unwrap();
            println!("{}", said.next().unwrap());
            println!("app.db-wal is there: {}", there("app.db-wal"));
            writeln!(go).unwrap();
            println!("exit without an error: {}", c.wait().unwrap().success());
            let c = Connection::open(db).unwrap();
            println!("then the file has rows: {}, of the new ones {}", say(number(&c, "SELECT count(*) FROM t")), how_many(&c, "new"));
            println!("integrity_check: {}", integrity(&c));
        }
        // A program opens a database, forks, closes its connection and ends, as a
        // daemon is started; the child goes on with its copy of the connection.
        // Between its read and its write another program commits, or is refused.
        "daemon-beside-other-program" => {
            fill(db, "a");
            let mut c = child("daemon", db);
            let mut said = BufReader::new(c.stdout.take().unwrap()).lines().map(|l| l.unwrap());
            println!("the child: {}", said.next().unwrap());
            let mut lost = vec![];
            for i in 1000..1003 {
                if shell(db, &format!("INSERT INTO t VALUES ({i}, 'other', NULL)")) == "ok" { lost.push(i) }
            }
            eprintln!("NOTE the other program committed {} rows", lost.len());
            writeln!(c.stdin.take().unwrap()).unwrap();
            println!("the child: {}", said.next().unwrap());
            assert_eq!(said.next().unwrap(), "DONE");
            c.wait().unwrap();
            let c = Connection::open(db).unwrap();
            let committed = lost.len();
            lost.retain(|i| number(&c, &format!("SELECT id FROM t WHERE id={i}")).is_err());
            println!("rows the other program committed: {committed}, and that are gone: {}", lost.len());
            println!("integrity_check: {}", integrity(&c));
        }
        // The program ends without an error, its connection is in a static.
        "exit-without-close" => {
            fill(db, "a");
            let mut c = child("exits", db);
            println!("exit without an error: {}", c.wait().unwrap().success());
            println!("app.db-journal is left: {}", there("app.db-journal"));
            println!("the other program: {}", shell(db, "SELECT count(*) FROM t"));
            println!("the other program, read-only: {}", shell("file:app.db?mode=ro", "SELECT count(*) FROM t"));
        }
        // The folder gets its final name while the database is open.
        "folder-renamed" => {
            fs::create_dir("new").unwrap();
            let c = Connection::open("new/app.db").unwrap();
            c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1)").unwrap();
            fs::rename("new", "data").unwrap();
            drop(c);
            println!("closed; data/app.db-journal is left: {}", there("data/app.db-journal"));
            println!("the other program: {}", shell("data/app.db", "SELECT count(*) FROM t"));
        }
        // A log is rotated: the old file is renamed, a new one made, and then
        // the connection to the old one closed.
        "file-rotated" => {
            let old = Connection::open(db).unwrap();
            old.execute_batch("CREATE TABLE t(x)").unwrap();
            fs::rename(db, "app.1.db").unwrap();
            let new = Connection::open(db).unwrap();
            println!("new file: {}", say(new.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1)").map(|()| "ok")));
            println!("BEGIN; INSERT: {}", say(new.execute_batch("BEGIN; INSERT INTO t VALUES (2)").map(|()| "ok")));
            drop(old);
            println!("the old one is closed; COMMIT: {}", say(new.execute_batch("COMMIT").map(|()| "ok")));
            drop(new);
            println!("rows: {}", say(Connection::open(db).and_then(|c| number(&c, "SELECT count(*) FROM t"))));
            println!("app.db-journal is left: {}", there("app.db-journal"));
        }
        "long-name" => {
            for n in [244, 245, 247] {
                let c = Connection::open("a".repeat(n)).unwrap();
                println!("a name of {n} bytes: {}", say(c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1)").map(|()| "ok")));
            }
        }
        // Two processes read in turns, each for 300 ms; a third has one row to
        // write, by the VFS "unix", and rusqlite's 5 seconds to wait.
        "writer-beside-readers" => {
            fill(db, "a");
            let a = child("reads-in-turns", db);
            sleep(ms(150));
            let b = child("reads-in-turns", db);
            sleep(ms(500));
            let c = Connection::open("file:app.db?vfs=unix").unwrap();
            let r = c.execute("INSERT INTO t VALUES (1000, 'b', 0)", []);
            println!("INSERT: {}", say(r));
            [a, b].into_iter().for_each(|mut c| drop(c.wait()));
        }
        // The program brings its tables up to date, opens a read-only
        // connection, closes the first one and goes on with that.
        "read-only-after-migration" => {
            let other = || String::from_utf8(child("read", db).wait_with_output().unwrap().stdout).unwrap().trim().to_owned();
            fill(db, "a");
            let c = read_only(db);
            println!("read-only alone: {}, another process that reads: {}", how_many(&c, "a"), other());
            drop(c);
            let w = Connection::open(db).unwrap();
            w.execute("UPDATE t SET v='b'", []).unwrap();
            let c = read_only(db);
            drop(w);
            println!("read-only, one that writes was closed: {}, another process that reads: {}", how_many(&c, "b"), other());
        }
        // Two processes read at the same time, the second by a user who may
        // not write to the folder ($OTHER_USER runs a command as one).
        "readers-of-two-users" => {
            fill(db, "a");
            let step = |c: &mut Child, line: &str| {
                writeln!(c.stdin.as_mut().unwrap()).unwrap();
                let mut b = vec![0; line.len()];
                c.stdout.as_mut().unwrap().read_exact(&mut b).unwrap();
                assert_eq!(b, line.as_bytes());
            };
            let mut a = ready("two-steps", db);
            let me = env::current_exe().unwrap().display().to_string();
            let mut b = Command::new("sudo").args(["-n", "-u", "nobody", &me, "child", "two-steps", db])
                .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            let mut byte = [0; 6];
            b.stdout.as_mut().unwrap().read_exact(&mut byte).unwrap();
            step(&mut a, "DONE\n");
            step(&mut b, "DONE\n");
            for mut c in [a, b] {
                writeln!(c.stdin.as_mut().unwrap()).unwrap();
                println!("ended well: {}", c.wait().unwrap().success());
            }
            println!("app.db-journal is left: {}", there("app.db-journal"));
            println!("the other program: {}", shell(db, "SELECT count(*) FROM t"));
        }
        // A FAT volume has no symbolic links ($FAT: a folder on one).
        "fat-volume" => {
            let db = format!("{}/app.db", env::var("FAT").unwrap());
            let c = Connection::open(&db).unwrap();
            c.execute_batch("CREATE TABLE t(who); INSERT INTO t VALUES ('first'); BEGIN; INSERT INTO t VALUES ('mine')").unwrap();
            let other = shell(&db, "INSERT INTO t VALUES ('theirs'); SELECT 'committed'");
            println!("COMMIT: {}", say(c.execute_batch("COMMIT").map(|()| "ok")));
            drop(c);
            let who = shell(&db, "SELECT group_concat(who) FROM t");
            println!("the other program was told that its row is committed: {}", other == "committed");
            println!("a commit was lost: {} ({who})", other == "committed" && !who.contains("theirs"));
        }
        // Two processes, both read-only, one without a busy timeout, in rounds
        // of 10 s until it is refused once. (a race)
        "readers-refuse-each-other" => {
            fill(db, "a");
            let c = read_only(db);
            c.busy_timeout(Duration::ZERO).unwrap();
            let (begin, mut n, mut all) = (Instant::now(), 0, 0);
            while n == 0 && begin.elapsed() < Duration::from_secs(80) {
                let mut other = child("poll", db);
                while other.try_wait().unwrap().is_none() {
                    all += 1;
                    n += matches!(number(&c, "SELECT id FROM t LIMIT 1"), Err(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy)) as u32;
                }
            }
            println!("nobody writes; a reader was told \"database is locked\": {}", n > 0);
            eprintln!("NOTE {n} of {all} reads");
        }
        // $OTHER_BUILD is this program with another feature of the crate; the
        // first ends with its connection open.
        "other-build-after-exit" => {
            fill(db, "a");
            println!("exit without an error: {}", child("exits", db).wait().unwrap().success());
            for _ in 0..2 {
                let o = Command::new(env::var("OTHER_BUILD").unwrap()).args(["child", "open-and-read", db]).output().unwrap();
                println!("the other build reads: {}", String::from_utf8_lossy(&o.stdout).trim());
            }
        }
        other => panic!("no case {other}"),
    }
}
