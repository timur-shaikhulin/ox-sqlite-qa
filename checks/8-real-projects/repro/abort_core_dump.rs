use rusqlite::Connection;
use std::{fs::OpenOptions, io::Write, process::Command, time::Instant};

fn child(what: &str) -> ! {
    let mut dbs = Vec::new();
    let mut memory = Vec::new();
    match what {
        "no database" => {}
        "4 GiB of memory that is never touched, no database" => memory.push(vec![0u8; 4 << 30]),
        n => {
            for _ in 0..n[..1].parse::<usize>().unwrap() {
                let c = Connection::open_in_memory().unwrap();
                c.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES(1)").unwrap();
                dbs.push(c);
            }
        }
    }
    std::hint::black_box((&dbs, &memory));
    std::process::abort()
}

fn main() {
    if let Some(what) = std::env::args().nth(1) {
        child(&what);
    }
    let mut times = OpenOptions::new().append(true).create(true).open("/tmp/times.txt").unwrap();
    let me = std::env::current_exe().unwrap();
    for what in ["no database", "1 database", "3 databases", "4 GiB of memory that is never touched, no database"] {
        let t = Instant::now();
        let status = Command::new(&me).arg(what).status().unwrap();
        let s = t.elapsed().as_secs_f64();
        println!("abort() with {what}: {status}; ends within 1 s: {}", s < 1.0);
        writeln!(times, "{} {what}: {s:.2} s", std::env::current_dir().unwrap().file_name().unwrap().display()).unwrap();
    }
}
