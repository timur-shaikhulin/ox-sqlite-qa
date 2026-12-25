//! What Windows lets others do with the files of a database that is open, and whether SQLite's own work goes on.
use rusqlite::Connection;
use std::{fs, path::PathBuf};
fn how(r: std::io::Result<()>) -> String { match r { Ok(()) => "ok".into(), Err(e) => format!("error {}", e.raw_os_error().unwrap_or(0)) } }
fn did(r: rusqlite::Result<()>) -> String { match r { Ok(()) => "ok".into(), Err(e) => e.to_string() } }
fn main() {
    let d = std::env::temp_dir().join(format!("stays-{}", std::process::id()));
    for mode in ["DELETE", "TRUNCATE", "PERSIST", "WAL"] {
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let f = |n: &str| -> PathBuf { d.join(n) };
        let db = Connection::open(f("a.db")).unwrap();
        db.execute("ATTACH ?1 AS b", [f("b.db").to_str().unwrap()]).unwrap();
        db.execute_batch(&format!("PRAGMA main.journal_mode={mode}; PRAGMA b.journal_mode={mode}; PRAGMA temp_store=FILE; PRAGMA cache_size=5")).unwrap();
        println!("{mode}: commit in two files: {}", did(db.execute_batch(
            "BEGIN; CREATE TABLE main.t(a); CREATE TABLE b.t(a);
             WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2000) INSERT INTO main.t SELECT randomblob(900) FROM n;
             INSERT INTO b.t SELECT a FROM main.t; COMMIT")));
        println!("{mode}: temporary table and sort: {}", did(db.execute_batch("CREATE TEMP TABLE s AS SELECT a FROM main.t ORDER BY a; DROP TABLE s")));
        println!("{mode}: rollback: {}", did(db.execute_batch("BEGIN; DELETE FROM main.t; DELETE FROM b.t; ROLLBACK")));
        println!("{mode}: vacuum: {}", did(db.execute_batch("VACUUM")));
        for n in ["a.db", "b.db"] {
            println!("{mode}: others rename {n}: {}, delete it: {}", how(fs::rename(f(n), f("away"))), how(fs::remove_file(f(n))));
        }
        println!("{mode}: others put a file over a.db: {}", how(fs::write(f("x"), b"x").and_then(|_| fs::rename(f("x"), f("a.db")))));
        let _ = fs::remove_file(f("x"));
        println!("{mode}: commit after it: {}", did(db.execute_batch("INSERT INTO main.t VALUES (1); INSERT INTO b.t VALUES (1)")));
        {
            let ro = Connection::open_with_flags(f("b.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            let n: i64 = ro.query_row("SELECT count(*) FROM t", [], |r| r.get(0)).unwrap();
            println!("{mode}: a read-only connection sees {n}");
        }
        // two connections beside each other, the second closes last
        let two = Connection::open(f("a.db")).unwrap();
        let n: i64 = two.query_row("SELECT count(*) FROM t", [], |r| r.get(0)).unwrap();
        drop(db);
        println!("{mode}: another connection sees {n}; b.db is closed, others rename it: {}", how(fs::rename(f("b.db"), f("b2.db"))));
        println!("{mode}: a.db is open in it, others rename it: {}", how(fs::rename(f("a.db"), f("away"))));
        println!("{mode}: it writes: {}, integrity_check: {}", did(two.execute_batch("INSERT INTO t VALUES (2)")), two.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).unwrap());
        drop(two);
        let mut left: Vec<_> = fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        println!("{mode}: all closed, left: {left:?}; rename a.db: {}, delete it: {}", how(fs::rename(f("a.db"), f("a2.db"))), how(fs::remove_file(f("a2.db"))));
    }
    // (what differs, and has to: the files that SQLite's Unix code deletes itself)
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    let db = Connection::open(d.join("j.db")).unwrap();
    db.execute_batch("CREATE TABLE t(a); BEGIN; INSERT INTO t VALUES (1)").unwrap();
    println!("NOTE others delete the journal of a transaction: {}", how(fs::remove_file(d.join("j.db-journal"))));
    println!("NOTE commit: {}", did(db.execute_batch("COMMIT")));
    drop(db);
    let _ = fs::remove_dir_all(&d);
}
