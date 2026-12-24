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
        // small transactions that write, and opening the file for one read
        let mut one = |what: &str, n: i64, f2: &mut dyn FnMut(i64)| {
            let t = Instant::now();
            (0..n).for_each(|i| f2(i));
            writeln!(f, "  {what}, {n} times: {:?}", t.elapsed()).unwrap();
        };
        unix.pragma_update(None, "synchronous", "off").unwrap();
        one("VFS unix, synchronous=off: UPDATE", 3000, &mut |i| { unix.execute("UPDATE t SET a='x'||?1 WHERE id=?1", [i + 1]).unwrap(); });
        drop(unix.query_row("SELECT 1", [], |_| Ok(())));
        one("open read-only, read, close", 2000, &mut |i| {
            let c = Connection::open_with_flags("app.db", flags).unwrap();
            c.query_row("SELECT length(a) FROM t WHERE id=?1", [i + 1], |r| r.get::<_, i64>(0)).unwrap();
        });
        one("open, read, close", 2000, &mut |i| {
            let c = Connection::open("app2.db").unwrap();
            if i == 0 { c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT); INSERT INTO t VALUES(1,'x')").unwrap(); }
            c.query_row("SELECT length(a) FROM t WHERE id=1", [], |r| r.get::<_, i64>(0)).unwrap();
        });
        one("exists(): a read-only one for a pragma", 2000, &mut |_| {
            let c = Connection::open_with_flags("app2.db", flags).unwrap();
            c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap();
        });
    }
}
