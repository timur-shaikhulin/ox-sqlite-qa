use rusqlite::Connection;
use std::{process::Command, time::Instant};

fn main() {
    if let Some(databases) = std::env::args().nth(1) {
        let mut open = Vec::new();
        for _ in 0..databases.parse().unwrap() {
            let db = Connection::open_in_memory().unwrap();
            db.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES(1)").unwrap();
            open.push(db);
        }
        std::process::abort();
    }
    for databases in ["0", "1", "3"] {
        let start = Instant::now();
        let status = Command::new(std::env::current_exe().unwrap()).arg(databases).status().unwrap();
        println!("crash with {databases} open databases: {status}; over within 2 s: {}", start.elapsed().as_secs() < 2);
    }
}
