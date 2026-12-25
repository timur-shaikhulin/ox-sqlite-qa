use rusqlite::{params, Connection};
use std::time::Instant;
use std::sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering}};
fn cpu() -> f64 {
    let s = std::fs::read_to_string("/proc/self/stat").unwrap();
    let r: Vec<&str> = s.rsplit(')').next().unwrap().split_whitespace().collect();
    (r[11].parse::<f64>().unwrap() + r[12].parse::<f64>().unwrap()) * 10.0
}
fn time<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let (c, t) = (cpu(), Instant::now());
    let r = f();
    println!("{what}\t{:.1}\t{:.0}", t.elapsed().as_secs_f64() * 1e3, cpu() - c);
    r
}
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS item(grp INTEGER NOT NULL, a TEXT NOT NULL, b TEXT NOT NULL, at INTEGER, body TEXT, PRIMARY KEY(grp,a,b));
  CREATE INDEX IF NOT EXISTS item_at ON item(grp,at,a);
  CREATE TABLE IF NOT EXISTS prop(a TEXT NOT NULL, n INTEGER NOT NULL, k TEXT NOT NULL, v TEXT NOT NULL, PRIMARY KEY(a,n));
  CREATE INDEX IF NOT EXISTS prop_kv ON prop(k,v,a);";
fn open(p: &str) -> Connection {
    let c = Connection::open(p).unwrap();
    c.execute_batch("PRAGMA auto_vacuum=INCREMENTAL; PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=1000; PRAGMA cache_size=-16384;").unwrap();
    c.execute_batch(SCHEMA).unwrap();
    c
}
fn put(c: &mut Connection, first: i64, n: i64, body: &str) {
    let tx = c.transaction().unwrap();
    {
        let mut s = tx.prepare_cached("INSERT INTO item VALUES(1,?1,?2,?3,?4)").unwrap();
        for i in first..first + n { s.execute(params![format!("a-{:06}", (i * 7919) % 1_000_003), "s", i, body]).unwrap(); }
    }
    tx.commit().unwrap();
}
fn checkpoint(c: &Connection, how: &str) -> (i64, i64, i64) {
    c.query_row(&format!("PRAGMA wal_checkpoint({how})"), [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap()
}
fn pages(c: &Connection) -> (i64, i64) {
    (c.query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap(), c.query_row("PRAGMA freelist_count", [], |r| r.get(0)).unwrap())
}
fn main() {
    let big = "x".repeat(65536);
    time("open 100 new files", || for i in 0..100 { drop(open(&format!("n{i}.db"))); });
    let mut c = open("a.db");
    time("40 commits of 500 small rows", || for i in 0..40 { put(&mut c, i * 500, 500, "body of a row") });
    time("40 more + checkpoint PASSIVE", || for i in 40..80 { put(&mut c, i * 500, 500, "body of a row"); checkpoint(&c, "PASSIVE"); });
    time("40 more + checkpoint TRUNCATE", || for i in 80..120 { put(&mut c, i * 500, 500, "body of a row"); checkpoint(&c, "TRUNCATE"); });
    time("300 commits of 1 row", || for i in 0..300 { put(&mut c, 70_000 + i, 1, "body of a row") });
    time("300 commits of 1 row + checkpoint TRUNCATE", || for i in 0..300 { put(&mut c, 80_000 + i, 1, "body of a row"); checkpoint(&c, "TRUNCATE"); });
    time("5000 x page_count, freelist_count", || for _ in 0..5000 { pages(&c); });
    time("count(*) x 20", || for _ in 0..20 { c.query_row("SELECT count(*) FROM item", [], |r| r.get::<_, i64>(0)).unwrap(); });
    time("open, read, close x 1000 beside the writer", || for _ in 0..1000 {
        let r = Connection::open("a.db").unwrap();
        r.execute_batch("PRAGMA query_only=ON; PRAGMA busy_timeout=1000;").unwrap();
        r.query_row("SELECT body FROM item WHERE grp=1 LIMIT 1", [], |r| r.get::<_, String>(0)).unwrap();
    });
    // a second thread that opens, counts and closes while this one writes
    let stop = Arc::new(AtomicBool::new(false)); let n = Arc::new(AtomicU64::new(0));
    let t = { let (stop, n) = (stop.clone(), n.clone()); std::thread::spawn(move || while !stop.load(Ordering::Relaxed) {
        let r = Connection::open("a.db").unwrap();
        r.execute_batch("PRAGMA busy_timeout=1000;").unwrap();
        r.query_row("SELECT count(*) FROM item", [], |r| r.get::<_, i64>(0)).unwrap();
        n.fetch_add(1, Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }) };
    time("40 commits of 500 + PASSIVE beside a reader", || for i in 0..40 { put(&mut c, 100_000 + i * 500, 500, "body of a row"); checkpoint(&c, "PASSIVE"); });
    let mut busy = 0;
    time("40 commits of 500 + TRUNCATE beside a reader", || for i in 0..40 { put(&mut c, 130_000 + i * 500, 500, "body of a row"); busy += checkpoint(&c, "TRUNCATE").0; });
    stop.store(true, Ordering::Relaxed); t.join().unwrap();
    println!("  reads of the other thread: {}, checkpoints that said busy: {busy}", n.load(Ordering::Relaxed));
    time("VACUUM of the small rows", || c.execute_batch("VACUUM").unwrap());
    time("close", || drop(c));
    let mut c = open("b.db");
    time("40 commits of 10 rows of 64 KB", || for i in 0..40 { put(&mut c, i * 10, 10, &big) });
    time("40 more + checkpoint TRUNCATE", || for i in 40..80 { put(&mut c, i * 10, 10, &big); checkpoint(&c, "TRUNCATE"); });
    time("read them all", || c.query_row("SELECT sum(length(body)+(body GLOB '*y')) FROM item", [], |r| r.get::<_, i64>(0)).unwrap());
    time("delete all of them", || c.execute("DELETE FROM item", []).unwrap());
    time("checkpoint TRUNCATE", || checkpoint(&c, "TRUNCATE"));
    println!("  pages, free: {:?}", pages(&c));
    let mut rounds = 0;
    time("incremental_vacuum(1024) until none is free", || while pages(&c).1 > 0 { rounds += 1;
        let mut s = c.prepare("PRAGMA incremental_vacuum(1024)").unwrap(); let mut r = s.query([]).unwrap(); while r.next().unwrap().is_some() {} 
        drop(r); drop(s); checkpoint(&c, "TRUNCATE"); });
    println!("  rounds {rounds}, pages, free: {:?}", pages(&c));
    time("VACUUM of nothing", || c.execute_batch("VACUUM").unwrap());
    let mut s = Connection::open("s.db").unwrap();
    s.execute_batch("PRAGMA auto_vacuum=INCREMENTAL; PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA cache_size=-2048;").unwrap();
    s.execute_batch(SCHEMA).unwrap();
    time("400 values of 64 KB, also in an index, no journal", || {
        let tx = s.transaction().unwrap();
        for i in 0..400 { tx.prepare_cached("INSERT INTO prop VALUES('w',?1,?2,?3)").unwrap().execute(params![i, format!("field-{i}"), &big]).unwrap(); }
        tx.commit().unwrap();
    });
    time("VACUUM of them", || s.execute_batch("VACUUM").unwrap());
    time("close", || drop(s));
}
