// Looking things up in a file, each time a transaction of its own (no BEGIN), by
// connections that do not keep the file: one opened read-only and one with the
// VFS "unix". The measure is the same work by an ordinary connection.
use rusqlite::{Connection, OpenFlags};
use std::time::{Duration, Instant};

const READS: i64 = 50_000;

fn read(db: &Connection) -> Duration {
    let mut s = db.prepare("SELECT length(a) FROM t WHERE id=?1").unwrap();
    // (the best of three)
    (0..3).map(|_| {
        let t = Instant::now();
        for i in 0..READS {
            s.query_row([i % 10_000 + 1], |r| r.get::<_, i64>(0)).unwrap();
        }
        t.elapsed()
    }).min().unwrap()
}

fn main() {
    let db = Connection::open("app.db").unwrap();
    db.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT);
        WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<10000)
        INSERT INTO t SELECT x, 'row '||x FROM n").unwrap();
    let mut times = vec![("ordinary connection", read(&db))];
    drop(db);
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY;
    times.push(("read-only connection", read(&Connection::open_with_flags("app.db", flags).unwrap())));
    let unix = Connection::open_with_flags_and_vfs("app.db", OpenFlags::default(), "unix").unwrap();
    times.push(("connection with the VFS unix", read(&unix)));
    for (what, t) in &times[1..] {
        println!("{what}: {READS} reads take less than 5 times as long as by an ordinary one: {}", *t < times[0].1 * 5);
    }
    if let Some(f) = std::env::var_os("COUNTS") {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(f).unwrap();
        writeln!(f, "{times:?}").unwrap();
    }
}
