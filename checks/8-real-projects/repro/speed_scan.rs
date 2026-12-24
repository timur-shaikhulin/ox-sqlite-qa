use rusqlite::{params, Connection};
use std::{collections::BTreeMap, io::Write, time::Instant};

const FULL: &str = "SELECT * FROM revlog WHERE id < ?1 AND cid < ?1 AND cid IN (SELECT id FROM cards WHERE queue != 0) AND ease BETWEEN 1 AND 4 AND (type != 3 OR factor != 0) ORDER BY cid";

fn main() {
    let _ = std::fs::remove_file("a.db");
    let mut db = Connection::open("a.db").unwrap();
    db.execute_batch("CREATE TABLE cards(id INTEGER PRIMARY KEY, nid INTEGER, queue INTEGER, data TEXT);
        CREATE TABLE revlog(id INTEGER PRIMARY KEY, cid INTEGER, usn INTEGER, ease INTEGER, ivl INTEGER, lastIvl INTEGER, factor INTEGER, time INTEGER, type INTEGER);
        CREATE INDEX ix_revlog_usn ON revlog(usn); CREATE INDEX ix_revlog_cid ON revlog(cid);").unwrap();
    let tx = db.transaction().unwrap();
    let base = 1500000000000i64;
    for i in 0..10000i64 {
        tx.prepare_cached("INSERT INTO cards VALUES(?,?,?,'')").unwrap().execute(params![base + i * 1000, base + i * 900, (i % 7 != 0) as i64 * 2]).unwrap();
    }
    for i in 0..100000i64 {
        tx.prepare_cached("INSERT INTO revlog VALUES(?,?,?,?,?,?,?,?,?)").unwrap()
            .execute(params![base + 20000000 + i * 731, base + (i * 7919 % 10000) * 1000, 5, i % 4 + 1, i % 300, i % 100, 2500, i % 60000, i % 4]).unwrap();
    }
    tx.commit().unwrap();
    drop(db);
    let mut best: BTreeMap<&str, f64> = BTreeMap::new();
    let mut plan = String::new();
    for _ in 0..7 {
        let db = Connection::open("a.db").unwrap();
        for (what, sql) in [
            ("a the whole query", FULL),
            ("b without ORDER BY", &FULL[..FULL.len() - 13]),
            ("c only ORDER BY +cid", "SELECT * FROM revlog WHERE id < ?1 ORDER BY +cid"),
            ("d only the scan", "SELECT * FROM revlog WHERE id < ?1"),
            ("e scan by the index", "SELECT * FROM revlog WHERE id < ?1 ORDER BY cid"),
            ("f only IN", "SELECT count(*) FROM revlog WHERE id < ?1 AND +cid IN (SELECT id FROM cards WHERE queue != 0)"),
        ] {
            let t = Instant::now();
            let mut st = db.prepare(sql).unwrap();
            let n = st.column_count();
            let mut rows = st.query([i64::MAX]).unwrap();
            let mut sum = 0i64;
            while let Some(r) = rows.next().unwrap() {
                for c in 0..n {
                    sum = sum.wrapping_add(r.get::<_, i64>(c).unwrap());
                }
            }
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let b = best.entry(what).or_insert(f64::MAX);
            *b = b.min(ms);
            std::hint::black_box(sum);
        }
        plan = db.prepare(&format!("EXPLAIN QUERY PLAN {FULL}")).unwrap().query_map([1], |r| r.get::<_, String>(3)).unwrap().map(|x| x.unwrap()).collect::<Vec<_>>().join("; ");
    }
    println!("{plan}");
    let mut f = std::fs::OpenOptions::new().append(true).create(true).open("/tmp/speed.txt").unwrap();
    for (k, v) in best {
        writeln!(f, "{} {k}: {v:.1} ms", std::env::current_dir().unwrap().display()).unwrap();
    }
}
