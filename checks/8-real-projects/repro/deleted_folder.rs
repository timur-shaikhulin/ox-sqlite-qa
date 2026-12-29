//! What a connection with busy_timeout=1000 does after its files are deleted, against controls.
use rusqlite::Connection;
use std::{fs, path::Path, time::Instant};

fn open(p: &Path, mode: &str) -> Connection {
    let c = Connection::open(p).unwrap();
    c.execute_batch(&format!(
        "PRAGMA auto_vacuum=INCREMENTAL; PRAGMA journal_mode={mode}; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=1000;
         CREATE TABLE IF NOT EXISTS t(k TEXT PRIMARY KEY, v TEXT); INSERT OR REPLACE INTO t VALUES('a','0');"
    ))
    .unwrap();
    c
}

fn timed<T: std::fmt::Debug>(what: &str, f: impl FnOnce() -> rusqlite::Result<T>) {
    let t = Instant::now();
    let r = f();
    let ms = t.elapsed().as_millis();
    let class = if ms < 300 { "fast" } else if ms < 1500 { "about 1 s" } else { "longer than 1.5 s" };
    println!("  {what}: {class}, {}", match r { Ok(v) => format!("Ok({v:?})"), Err(e) => format!("Err({e})") });
}

fn main() {
    for mode in ["WAL", "DELETE"] {
        for case in ["nothing deleted", "folder deleted", "files deleted, folder kept", "reopened after the writer's thread ends"] {
            println!("{mode}, {case}");
            let dir = Path::new("d");
            let _ = fs::remove_dir_all(dir);
            fs::create_dir(dir).unwrap();
            let p = dir.join("t.db");
            let c = open(&p, mode);
            match case {
                "folder deleted" => fs::remove_dir_all(dir).unwrap(),
                "files deleted, folder kept" => {
                    for e in fs::read_dir(dir).unwrap() { let e = e.unwrap().path(); if e.is_dir() { fs::remove_dir_all(e).unwrap() } else { fs::remove_file(e).unwrap() } }
                }
                _ => {}
            }
            timed("write", || c.execute("INSERT OR REPLACE INTO t VALUES('b','1')", []));
            timed("read", || c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)));
            timed("write again", || c.execute("INSERT OR REPLACE INTO t VALUES('c','1')", []));
            if case.starts_with("reopened") {
                let (tx, rx) = std::sync::mpsc::channel();
                let h = std::thread::spawn(move || { tx.send(()).unwrap(); drop(c); });
                rx.recv().unwrap();
                timed("open", || { let c = open(&p, mode); c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)) });
                h.join().unwrap();
            } else {
                timed("close", || c.close().map_err(|(_, e)| e));
            }
        }
    }
}
