use std::io::Write;
fn main() {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE t(path TEXT NOT NULL PRIMARY KEY, parent_path TEXT NULL)").unwrap();
    let paths: Vec<String> = (0..50000).map(|i| format!("foo/{i}")).collect();
    for n in [100usize, 1000, 30000] {
        let mut best = f64::MAX;
        for _ in 0..7 {
            let t = std::time::Instant::now();
            for c in paths.chunks(n) {
                let sql = format!("DELETE FROM t WHERE path IN ({})", vec!["?"; c.len()].join(","));
                db.execute(&sql, rusqlite::params_from_iter(c.iter().map(|p| p.as_str()))).unwrap();
            }
            best = best.min(t.elapsed().as_secs_f64());
        }
        let mut f = std::fs::OpenOptions::new().append(true).create(true).open("/tmp/speed.txt").unwrap();
        writeln!(f, "{} {n}: {:.1} ms", std::env::current_dir().unwrap().display(), best * 1000.0).unwrap();
    }
}
