// A program's "reset": the database's file is deleted and made anew while an
// idle connection to the old one is open. The old one had a log (WAL), whose
// -wal and -shm files stay (rtk's test of its connection cache does this).
use rusqlite::{Connection, Result};

const DB: &str = "store.db";

fn make() -> Result<Connection> {
    let db = Connection::open(DB)?;
    db.execute_batch("PRAGMA journal_mode=WAL")?;
    db.execute_batch("CREATE TABLE t(a)")?;
    Ok(db)
}

fn main() {
    let old = make().unwrap();
    std::fs::remove_file(DB).unwrap();

    let new = make();
    println!("the new database: {:?}", new.as_ref().map(|_| "made"));
    if let Ok(db) = &new {
        println!("insert: {:?}", db.execute("INSERT INTO t VALUES(1)", []));
    }
    drop(new);
    println!("once more: {:?}", make().map(|_| "made").map_err(|e| e.to_string()));
    drop(old);
    let n: Result<i64> = Connection::open(DB).and_then(|db| db.query_row("SELECT count(*) FROM t", [], |r| r.get(0)));
    println!("rows after the old connection is closed: {n:?}");
}
