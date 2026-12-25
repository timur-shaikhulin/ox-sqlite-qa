//! One process: everyday use of a file, #182 (long paths), #183 (names), #184 (what others may do with
//! an open file), #185 (local time).
use crate::{did, empty, io, list, processes::Other, sql, why};
use rusqlite::{Connection, backup::Backup, params};
use std::{fs, path::Path, time::Duration};

pub fn run(case: &str, dir: &Path, writer: &str, reader: &str) -> bool {
    match case {
        "basics" => basics(dir),
        "wal" => wal(dir),
        "vacuum" => vacuum(dir),
        "backup" => backup(dir),
        "threads" => threads(dir),
        "cross_delete" => cross(dir, "DELETE", writer, reader),
        "cross_wal" => cross(dir, "WAL", writer, reader),
        "path_ascii" => long_path(dir, 'n', 250),
        "path_letters" => path(&dir.join("日本"), "é.db"),
        "path_japanese_480" => long_path(dir, '日', 170),
        "path_japanese_537" => long_path(dir, '日', 189),
        "name_backslash" => name(dir, "C:\\"),
        "name_forward" => name(dir, "C:/"),
        "name_relative" => name(dir, ""),
        "name_lower_drive" => name(dir, "c:\\"),
        "others_delete" => others(dir, "DELETE"),
        "others_truncate" => others(dir, "TRUNCATE"),
        "others_persist" => others(dir, "PERSIST"),
        "others_wal" => others(dir, "WAL"),
        "journal_deleted" => journal_deleted(dir),
        _ if case.starts_with("zone_") => zone(),
        _ => return false,
    }
    true
}

/// n(i): the numbers 1 to `last`
fn numbers(last: u32) -> String {
    format!("WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<{last})")
}

fn basics(dir: &Path) {
    let file = dir.join("a.db");
    let mut c = Connection::open(&file).unwrap();
    println!("journal_mode: {}", sql(&c, "PRAGMA journal_mode"));
    println!("create: {}", did(c.execute_batch(
        "CREATE TABLE person(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, age INT, score REAL, photo BLOB);
         CREATE INDEX by_age ON person(age)")));
    let t = c.transaction().unwrap();
    {
        let mut insert = t.prepare("INSERT INTO person(name, age, score, photo) VALUES (?1, ?2, ?3, ?4)").unwrap();
        for i in 0..2000 {
            insert.execute(params![format!("Zoë {i}"), i % 90, f64::from(i) / 7.0, vec![i as u8; 100]]).unwrap();
        }
    }
    println!("commit: {}", did(t.commit()));
    println!("name taken: {}", did(c.execute("INSERT INTO person(name) VALUES ('Zoë 5')", [])));
    println!("rollback: {}", did(c.execute_batch("BEGIN; DELETE FROM person; ROLLBACK")));
    println!("update: {}, delete: {}", did(c.execute("UPDATE person SET age = age + 1 WHERE age < 10", [])), did(c.execute("DELETE FROM person WHERE age = 50", [])));
    println!("select: {}", sql(&c, "SELECT name, age, score, photo FROM person WHERE age BETWEEN 9 AND 11 ORDER BY id LIMIT 3"));
    println!("sort: {}", sql(&c, "SELECT count(*), sum(age), max(name), round(sum(score), 6) FROM (SELECT * FROM person ORDER BY photo, name DESC)"));
    println!("files: {}", list(dir));
    println!("close: {}", did(c.close().map_err(|(_, e)| e)));
    println!("files after it: {}", list(dir));
    let bytes = fs::read(&file).unwrap();
    let sum = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
    println!("the file: {} bytes, checksum {sum:x}", bytes.len());
    let c = Connection::open(&file).unwrap();
    println!("opened again: {}, integrity_check: {}", sql(&c, "SELECT count(*), sum(age) FROM person"), sql(&c, "PRAGMA integrity_check"));
}

/// Two connections in one process
fn wal(dir: &Path) {
    let file = dir.join("a.db");
    let a = Connection::open(&file).unwrap();
    println!("journal_mode: {}", sql(&a, "PRAGMA journal_mode=WAL"));
    println!("create: {}", did(a.execute_batch("CREATE TABLE t(i); INSERT INTO t VALUES (1)")));
    let b = Connection::open(&file).unwrap();
    println!("the reader begins: {}, sees {}", sql(&b, "BEGIN"), sql(&b, "SELECT count(*) FROM t"));
    println!("write beside it: {}", sql(&a, "INSERT INTO t VALUES (2)"));
    println!("the reader still sees {}", sql(&b, "SELECT count(*) FROM t"));
    println!("it ends: {}, and sees {}", sql(&b, "COMMIT"), sql(&b, "SELECT count(*) FROM t"));
    b.busy_timeout(Duration::from_millis(100)).unwrap();
    println!("one writes: {}, the other too: {}", sql(&a, "BEGIN IMMEDIATE"), sql(&b, "INSERT INTO t VALUES (3)"));
    println!("commit: {}, then the other: {}", sql(&a, "COMMIT"), sql(&b, "INSERT INTO t VALUES (3)"));
    println!("files: {}", list(dir));
    println!("checkpoint: {}", sql(&a, "PRAGMA wal_checkpoint(TRUNCATE)"));
    drop((a, b));
    println!("files after closing: {}", list(dir));
    let c = Connection::open(&file).unwrap();
    println!("opened again: {}, {}, {}", sql(&c, "PRAGMA journal_mode"), sql(&c, "SELECT count(*) FROM t"), sql(&c, "PRAGMA integrity_check"));
}

fn vacuum(dir: &Path) {
    let file = dir.join("a.db");
    let c = Connection::open(&file).unwrap();
    println!("fill: {}", did(c.execute_batch(&format!("CREATE TABLE t(i INTEGER PRIMARY KEY, b); {} INSERT INTO t SELECT i, zeroblob(700) FROM n", numbers(5000)))));
    println!("delete: {}", sql(&c, "DELETE FROM t WHERE i % 10"));
    println!("pages: {}, free: {}", sql(&c, "PRAGMA page_count"), sql(&c, "PRAGMA freelist_count"));
    println!("VACUUM: {}", sql(&c, "VACUUM"));
    println!("pages: {}, free: {}, file: {} bytes", sql(&c, "PRAGMA page_count"), sql(&c, "PRAGMA freelist_count"), fs::metadata(&file).unwrap().len());
    println!("VACUUM INTO: {}", did(c.execute("VACUUM INTO ?1", [dir.join("b.db").to_str().unwrap()])));
    let b = Connection::open(dir.join("b.db")).unwrap();
    for c in [c, b] {
        println!("rows: {}, integrity_check: {}", sql(&c, "SELECT count(*), sum(i), sum(length(b)) FROM t"), sql(&c, "PRAGMA integrity_check"));
    }
}

fn backup(dir: &Path) {
    let a = Connection::open(dir.join("a.db")).unwrap();
    println!("fill: {}", did(a.execute_batch(&format!(
        "PRAGMA journal_mode=WAL; CREATE TABLE t(i INTEGER PRIMARY KEY, b); {} INSERT INTO t SELECT i, zeroblob(700) FROM n", numbers(2000)))));
    let mut b = Connection::open(dir.join("b.db")).unwrap();
    println!("backup in steps, the source is in use: {}", did(Backup::new(&a, &mut b).and_then(|copy| {
        println!("a step: {:?}, a write to the source: {}", copy.step(50)?, sql(&a, "INSERT INTO t VALUES (5000, 'new')"));
        copy.run_to_completion(100, Duration::ZERO, None)
    })));
    println!("Connection::backup: {}", did(a.backup("main", dir.join("c.db"), None::<fn(rusqlite::backup::Progress)>)));
    let mut memory = Connection::open_in_memory().unwrap();
    println!("restore into memory: {}", did(memory.restore("main", dir.join("c.db"), None::<fn(rusqlite::backup::Progress)>)));
    let c = Connection::open(dir.join("c.db")).unwrap();
    for c in [a, b, c, memory] {
        println!("rows: {}, integrity_check: {}", sql(&c, "SELECT count(*), sum(i), max(b) FROM t"), sql(&c, "PRAGMA integrity_check"));
    }
}

fn threads(dir: &Path) {
    let file = dir.join("a.db");
    let c = Connection::open(&file).unwrap();
    c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(thread, i)").unwrap();
    std::thread::scope(|s| {
        for thread in 0..4 {
            let file = &file;
            s.spawn(move || {
                let c = Connection::open(file).unwrap();
                c.busy_timeout(Duration::from_secs(60)).unwrap();
                for i in 0..100 {
                    if let Err(e) = c.execute("INSERT INTO t VALUES (?1, ?2)", [thread, i]) {
                        println!("WRONG: a thread's insert: {}", why(e));
                    }
                }
            });
        }
    });
    println!("4 threads wrote: {}, integrity_check: {}", sql(&c, "SELECT thread, count(*), sum(i) FROM t GROUP BY thread"), sql(&c, "PRAGMA integrity_check"));
}

/// A file made by one engine, then read and changed by the other, then looked at by the first
fn cross(dir: &Path, mode: &str, writer: &str, reader: &str) {
    let file = dir.join("a.db");
    let look = [
        "SELECT count(*), sum(i), sum(length(s)), sum(r) FROM t",
        "SELECT i, s, r, b FROM t WHERE s = 'row 77 é'",
        "SELECT rowid FROM words WHERE words MATCH 'seven'",
        "SELECT type, name, sql FROM sqlite_schema WHERE name IN ('t', 'by_s')",
        "PRAGMA journal_mode",
        "PRAGMA integrity_check",
    ];
    let mut w = Other::start(writer, &file);
    println!("make: {}", w.ask(&format!("PRAGMA journal_mode={mode}")));
    w.must("CREATE TABLE t(i INTEGER PRIMARY KEY, s TEXT, r REAL, b BLOB)");
    w.must("CREATE INDEX by_s ON t(s)");
    w.must(&format!("{} INSERT INTO t SELECT i, 'row ' || i || ' é', i / 4.0, zeroblob(i % 600) FROM n", numbers(3000)));
    w.must("DELETE FROM t WHERE i % 7 = 1");
    w.must("CREATE VIRTUAL TABLE words USING fts5(w)");
    w.must("INSERT INTO words VALUES ('six seven'), ('eight')");
    w.end();
    println!("files: {}", list(dir));
    for (who, exe) in [("the other", reader), ("the first", writer)] {
        let mut o = Other::start(exe, &file);
        for q in look {
            println!("{who}: {}", o.ask(q));
        }
        println!("{who} writes: {}, {}", o.ask("INSERT INTO t(s, r) VALUES ('more', 0.5)"), o.ask("INSERT INTO words VALUES ('seven')"));
        o.end();
    }
}

/// #182: a path of so many characters
fn long_path(dir: &Path, letter: char, length: usize) {
    // DIR \ folder \ ... \ a.db, no name longer than 90 characters
    let mut folder = dir.to_str().unwrap().to_owned();
    let mut left = length - folder.len() - "\\a.db".len();
    while left > 0 {
        let n = if left > 92 { 87 } else { left - 1 };
        folder = format!("{folder}\\{}", letter.to_string().repeat(n));
        left -= n + 1;
    }
    path(Path::new(&folder), "a.db");
}

fn path(folder: &Path, name: &str) {
    fs::create_dir_all(folder).unwrap();
    let file = folder.join(name).into_os_string().into_string().unwrap();
    println!("{} characters, {} bytes", file.chars().count(), file.len());
    let c = match Connection::open(&file) {
        Ok(c) => c,
        Err(e) => return println!("open: {}", why(e).replace(&file, "PATH")),
    };
    println!("open: ok");
    println!("write: {}", did(c.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES (1)")).replace(&file, "PATH"));
    println!("WAL: {}, {}, files: {}", sql(&c, "PRAGMA journal_mode=WAL"), sql(&c, "INSERT INTO t VALUES (2)"), list(folder));
    drop(c);
    println!("open again: {}", Connection::open(&file).map_or_else(why, |c| sql(&c, "SELECT count(*) FROM t")).replace(&file, "PATH"));
}

/// #183: what the engine says is the file's name, for a name that begins with `start`
fn name(dir: &Path, start: &str) {
    let rest = dir.to_str().unwrap().strip_prefix("C:\\").expect("DIR is on C:");
    let given = match start {
        "" => "a.db".to_owned(),
        "C:/" => format!("C:/{}/a.db", rest.replace('\\', "/")),
        _ => format!("{start}{rest}\\a.db"),
    };
    std::env::set_current_dir(dir).unwrap();
    println!("opened as: {given}");
    let c = Connection::open(&given).unwrap();
    c.execute_batch("CREATE TABLE t(a)").unwrap();
    c.execute("ATTACH ?1 AS other", [given.replace("a.db", "b.db")]).unwrap();
    println!("path(): {}", c.path().unwrap_or("none"));
    println!("fs::metadata(path()): {}", io(fs::metadata(c.path().unwrap_or("none"))));
    for line in sql(&c, "PRAGMA database_list").split(", ") {
        let file = line.rsplit('|').next().unwrap();
        println!("database_list: {line}, fs::metadata: {}", io(fs::metadata(file)));
    }
    std::env::set_current_dir("C:\\").unwrap();
}

/// #184: others rename, delete or replace a database that is open. (An open file is refused to its own
/// process as to any other: Windows looks at how it was opened.)
fn others(dir: &Path, mode: &str) {
    for what in ["rename", "delete", "replace"] {
        for name in ["a.db", "b.db"] {
            empty(dir);
            let c = Connection::open(dir.join("a.db")).unwrap();
            c.execute("ATTACH ?1 AS b", [dir.join("b.db").to_str().unwrap()]).unwrap();
            c.execute_batch(&format!(
                "PRAGMA main.journal_mode={mode}; PRAGMA b.journal_mode={mode};
                 CREATE TABLE main.t(a); CREATE TABLE b.t(a); INSERT INTO main.t VALUES (1); INSERT INTO b.t VALUES (1)")).unwrap();
            let file = dir.join(name);
            println!("{what} {name} while it is open: {}", io(match what {
                "rename" => fs::rename(&file, dir.join("away")),
                "delete" => fs::remove_file(&file),
                _ => fs::write(dir.join("x"), b"x").and_then(|()| fs::rename(dir.join("x"), &file)),
            }));
            println!("  a commit after it: {}", did(c.execute_batch("BEGIN; INSERT INTO main.t VALUES (2); INSERT INTO b.t VALUES (2); COMMIT")));
        }
    }
    empty(dir);
    let c = Connection::open(dir.join("a.db")).unwrap();
    c.execute_batch(&format!("PRAGMA journal_mode={mode}; CREATE TABLE t(a)")).unwrap();
    let second = Connection::open(dir.join("a.db")).unwrap();
    println!("a second connection: {}", sql(&second, "SELECT count(*) FROM t"));
    drop((c, second));
    println!("after closing: rename: {}, delete: {}", io(fs::rename(dir.join("a.db"), dir.join("c.db"))), io(fs::remove_file(dir.join("c.db"))));
}

/// The difference of #184 that stays
fn journal_deleted(dir: &Path) {
    let c = Connection::open(dir.join("a.db")).unwrap();
    println!("a transaction: {}", did(c.execute_batch("CREATE TABLE t(a); BEGIN; INSERT INTO t VALUES (1)")));
    println!("delete its journal: {}", io(fs::remove_file(dir.join("a.db-journal"))));
    println!("COMMIT: {}", sql(&c, "COMMIT"));
}

/// #185: run.sh has set the system's zone. The times are around changes of the clocks.
fn zone() {
    let c = Connection::open_in_memory().unwrap();
    for time in ["2026-01-15 00:00", "2026-03-08 06:59", "2026-03-08 07:00", "2026-07-15 00:00", "2026-10-03 15:29", "2026-10-03 15:30", "2026-10-25 01:00"] {
        println!("{time} UTC: {}", sql(&c, &format!("SELECT datetime('{time}', 'localtime')")));
    }
}
