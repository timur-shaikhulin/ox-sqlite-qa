use rusqlite::{params, Connection};
use std::time::Instant;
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
const KEEP: &str = "DELETE FROM seen WHERE who=?1 AND rowid IN (SELECT rowid FROM seen WHERE who=?1 ORDER BY at DESC, rowid DESC LIMIT -1 OFFSET ?2)";
const INNER: &str = "SELECT rowid FROM seen WHERE who=?1 ORDER BY at DESC, rowid DESC LIMIT -1 OFFSET ?2";
fn fill(c: &Connection) {
    c.execute_batch("CREATE TABLE seen(who TEXT NOT NULL, what TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY(who, what)) STRICT;
       CREATE INDEX seen_what ON seen(what, at ASC); CREATE INDEX seen_at ON seen(at, what);
       WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i+1 FROM n WHERE i<399) INSERT INTO seen SELECT 'ST000000000000000000000', printf('%040x', i*7919), 1000+i/3 FROM n;").unwrap();
}
fn main() {
    let who = "ST000000000000000000000";
    let c = Connection::open_in_memory().unwrap(); fill(&c);
    const N: i64 = 3000;
    let many = |what: &str, sql: &str, args: &[&dyn rusqlite::ToSql]| time(what, || { let mut s = c.prepare(sql).unwrap();
        for _ in 0..N { let mut r = s.query(args).unwrap(); while r.next().unwrap().is_some() {} } });
    for _ in 0..2 {
    many("inner: sort 400, offset 400, no row", INNER, params![who, 400]);
    many("inner: sort 400, offset 399, one row", INNER, params![who, 399]);
    many("the same without ORDER BY", "SELECT rowid FROM seen WHERE who=?1 LIMIT -1 OFFSET ?2", params![who, 400]);
    many("ORDER BY at only", "SELECT rowid FROM seen WHERE who=?1 ORDER BY at DESC LIMIT -1 OFFSET ?2", params![who, 400]);
    many("ORDER BY +rowid DESC only", "SELECT rowid FROM seen WHERE who=?1 ORDER BY +rowid DESC LIMIT -1 OFFSET ?2", params![who, 400]);
    many("sort 400 LIMIT 1 (keeps one)", "SELECT rowid FROM seen WHERE who=?1 ORDER BY at DESC, rowid DESC LIMIT 1", params![who]);
    many("sort 400, no LIMIT, count outside", "SELECT count(*) FROM (SELECT rowid, at FROM seen WHERE who=?1 ORDER BY at DESC, rowid DESC LIMIT -1)", params![who]);
    many("count(*) of the 400", "SELECT count(*) FROM seen WHERE who=?1", params![who]);
    many("sum(at) of the 400", "SELECT sum(at) FROM seen WHERE who=?1", params![who]);
    many("sum(at) by full scan of the table", "SELECT sum(at) FROM seen NOT INDEXED", params![]);
    many("DELETE that keeps all 400", KEEP, params![who, 400]);
    time("prepare the DELETE each time", || for _ in 0..N { c.prepare(KEEP).unwrap(); });
    }
    let c = Connection::open("f.db").unwrap(); fill(&c);
    time("file: 1000 x insert one, delete the oldest", || for i in 0..1000i64 {
        c.execute("INSERT OR IGNORE INTO seen VALUES(?1,?2,?3)", params![who, format!("n{i:039}"), 5000 + i / 3]).unwrap();
        assert_eq!(c.execute(KEEP, params![who, 400]).unwrap(), 1);
    });
    c.execute_batch("PRAGMA synchronous=OFF").unwrap();
    time("the same with synchronous=OFF", || for i in 0..1000i64 {
        c.execute("INSERT OR IGNORE INTO seen VALUES(?1,?2,?3)", params![who, format!("m{i:039}"), 9000 + i / 3]).unwrap();
        assert_eq!(c.execute(KEEP, params![who, 400]).unwrap(), 1);
    });
    time("big sort: 1,000,000 rows", || c.query_row("WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i+1 FROM n WHERE i<999999) SELECT count(*), sum(x) FROM (SELECT i*7919%1000003 AS x FROM n ORDER BY 1 LIMIT -1)", [], |r| r.get::<_, i64>(0)).unwrap());
}
