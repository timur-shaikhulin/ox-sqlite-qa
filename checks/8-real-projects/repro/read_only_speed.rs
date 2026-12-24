// Many small reads by one connection opened read-only (rollback journal), each
// its own transaction, as a program does that looks things up in a file.
use rusqlite::{Connection, OpenFlags};
use std::time::Instant;
fn main() {
    let mut times = vec![];
    let db = Connection::open("app.db").unwrap();
    db.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT);
        WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<10000) INSERT INTO t SELECT x, 'row '||x FROM n").unwrap();
    let mut run = |what: &str, db: &Connection, begin: &str, end: &str| {
        let mut s = db.prepare("SELECT length(a) FROM t WHERE id=?1").unwrap();
        let mut sum = 0;
        for _ in 0..3 {
            let t = Instant::now();
            db.execute_batch(begin).unwrap();
            for i in 0..50_000i64 {
                sum += s.query_row([i % 10_000 + 1], |r| r.get::<_, i64>(0)).unwrap();
            }
            db.execute_batch(end).unwrap();
            times.push((what.to_owned(), t.elapsed()));
        }
        println!("{what}: {sum}");
    };
    run("read-write connection", &db, "", "");
    drop(db);
    let ro = Connection::open_with_flags("app.db", OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    run("read-only connection", &ro, "", "");
    run("read-only connection, one transaction", &ro, "BEGIN", "COMMIT");
    drop(ro);
    let t = Instant::now();
    for i in 0..2_000i64 {
        let c = Connection::open_with_flags("app.db", OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        c.query_row("SELECT length(a) FROM t WHERE id=?1", [i + 1], |r| r.get::<_, i64>(0)).unwrap();
    }
    times.push(("open read-only, read, close, 2000 times".into(), t.elapsed()));
    if let Some(f) = std::env::var_os("COUNTS") {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(f).unwrap();
        for (w, t) in &times { writeln!(f, "{:9.1} ms  {w}", t.as_secs_f64() * 1e3).unwrap(); }
        writeln!(f, "--").unwrap();
    }
}
