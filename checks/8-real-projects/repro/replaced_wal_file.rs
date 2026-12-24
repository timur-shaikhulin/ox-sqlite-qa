// A WAL database is deleted and made anew while a connection to the old file
// is open, then that connection is closed (rtk's test of its connection cache).
use rusqlite::{Connection, Result};
use std::path::Path;

fn make(path: &Path) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.execute_batch("PRAGMA journal_mode=WAL; BEGIN IMMEDIATE; CREATE TABLE t(a); COMMIT")?;
    Ok(db)
}

fn count(path: &Path) -> String {
    let n = |db: Connection| db.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0));
    format!("{:?}", Connection::open(path).and_then(n))
}

fn run(name: &str, delete_log: bool, close_first: bool) {
    let path = std::path::PathBuf::from(format!("{name}.db"));
    let old = make(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    if delete_log {
        std::fs::remove_file(format!("{name}.db-wal")).unwrap();
        std::fs::remove_file(format!("{name}.db-shm")).unwrap();
    }
    println!("== {name}");
    let new = match make(&path) {
        Ok(db) => db,
        Err(e) => return println!("the new database: {e:?}"),
    };
    let mut old = Some(old);
    if close_first {
        old = None;
    }
    println!("insert: {:?}", new.execute("INSERT INTO t VALUES(1)", []));
    println!("another connection sees {}", count(&path));
    drop(old);
    println!("after the old one is closed it sees {}", count(&path));
    println!("insert: {:?}", new.execute("INSERT INTO t VALUES(2)", []));
    println!("another connection sees {}", count(&path));
    drop(new);
    println!("after all are closed: {}", count(&path));
}

fn main() {
    run("log_stays", false, false);
    run("log_deleted", true, false);
    run("log_stays_closed_first", false, true);
    run("log_deleted_closed_first", true, true);
}
