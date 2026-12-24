use rusqlite::Connection;
use std::{collections::BTreeMap, io::Write, process::Command, time::Instant};

fn child(mode: &str) {
    match mode {
        "1 no database" => {}
        "2 open_in_memory" => drop(Connection::open_in_memory().unwrap()),
        "3 open_in_memory and SELECT 1" => {
            let _: i64 = Connection::open_in_memory().unwrap().query_row("SELECT 1", [], |r| r.get(0)).unwrap();
        }
        "4 open a file and read a row" => {
            let _: i64 = Connection::open("a.db").unwrap().query_row("SELECT count(*) FROM t", [], |r| r.get(0)).unwrap();
        }
        "5 the same, WAL" => {
            let _: i64 = Connection::open("w.db").unwrap().query_row("SELECT count(*) FROM t", [], |r| r.get(0)).unwrap();
        }
        "6 insert a row, WAL" => {
            Connection::open("w.db").unwrap().execute("INSERT INTO t VALUES(1)", []).unwrap();
        }
        "7 abort() after open_in_memory" => {
            let c = Connection::open_in_memory().unwrap();
            c.execute_batch("CREATE TABLE t(a)").unwrap();
            std::process::abort();
        }
        _ => {
            let _ = std::fs::remove_file("n.db");
            let c = Connection::open("n.db").unwrap();
            c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(a); INSERT INTO t VALUES(1)").unwrap();
        }
    }
}

fn main() {
    if let Some(m) = std::env::args().nth(1) {
        return child(&m);
    }
    for (f, m) in [("a.db", "DELETE"), ("w.db", "WAL")] {
        let c = Connection::open(f).unwrap();
        c.execute_batch(&format!("PRAGMA journal_mode={m}; CREATE TABLE t(a); INSERT INTO t VALUES(1)")).unwrap();
    }
    let me = std::env::current_exe().unwrap();
    let mut res: BTreeMap<&str, f64> = BTreeMap::new();
    for m in ["1 no database", "2 open_in_memory", "3 open_in_memory and SELECT 1", "4 open a file and read a row", "5 the same, WAL", "6 insert a row, WAL", "8 make a new WAL file"] {
        for _ in 0..3 {
            let t = Instant::now();
            for _ in 0..20 {
                Command::new(&me).arg(m).status().unwrap();
            }
            let ms = t.elapsed().as_secs_f64() * 1000.0 / 20.0;
            let b = res.entry(m).or_insert(f64::MAX);
            *b = b.min(ms);
        }
    }
    let mut f = std::fs::OpenOptions::new().append(true).create(true).open("/tmp/speed.txt").unwrap();
    for (k, v) in res {
        writeln!(f, "{} {k}: {v:.2} ms", std::env::current_dir().unwrap().display()).unwrap();
    }
}
