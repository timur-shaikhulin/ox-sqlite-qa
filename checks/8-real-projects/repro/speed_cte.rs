use std::io::Write;
fn main() {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    let mut best = f64::MAX;
    for _ in 0..7 {
        let t = std::time::Instant::now();
        let _: i64 = db.query_row("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1000000) SELECT SUM(i) FROM n", [], |r| r.get(0)).unwrap();
        best = best.min(t.elapsed().as_secs_f64());
    }
    let mut f = std::fs::OpenOptions::new().append(true).create(true).open("/tmp/speed.txt").unwrap();
    writeln!(f, "{} {:.1} ms", std::env::current_dir().unwrap().display(), best * 1000.0).unwrap();
}
