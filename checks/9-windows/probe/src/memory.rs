//! #177: statements that need much memory in one call. Each case is a process of its own; what fails
//! is tried again on the same connection. CASE_beside_7: with 7 other databases open, since ox-sqlite
//! gives a database on Windows less memory to begin with, the more there are.
use crate::{did, processes::Other, sql};
use rusqlite::Connection;
use std::path::Path;

pub fn run(case: &str, dir: &Path, writer: &str) -> bool {
    let file = dir.join("a.db");
    let memory = || Connection::open_in_memory().unwrap();
    let (statement, others) = case.strip_suffix("_beside_7").map_or((case, 0), |s| (s, 7));
    let _others: Vec<_> = (0..others).map(|_| memory()).collect();
    match statement {
        "memory_value" => twice(&memory(), "INSERT INTO t SELECT randomblob(40000000)"),
        "memory_value_file" => twice(&Connection::open(&file).unwrap(), "INSERT INTO t SELECT randomblob(40000000)"),
        "memory_rows" => twice(
            &memory(),
            "WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<200000) INSERT INTO t SELECT randomblob(500) FROM n",
        ),
        "memory_cache" => {
            let c = filled(&file, writer, 130_000);
            println!("cache_size: {}", sql(&c, "PRAGMA cache_size=-64000"));
            for time in ["first", "again"] {
                println!("read 130 MB, {time}: {}", sql(&c, "SELECT count(*), sum(length(b)) FROM t"));
            }
        }
        "memory_index" => {
            let c = filled(&file, writer, 90_000);
            println!("temp_store: {}", sql(&c, "PRAGMA temp_store=memory"));
            for time in ["first", "again"] {
                println!("drop: {}", did(c.execute_batch("DROP INDEX IF EXISTS x")));
                println!("CREATE INDEX on 90 MB, {time}: {}", did(c.execute_batch("CREATE INDEX x ON t(b)")));
            }
        }
        "memory_vacuum" => {
            let c = filled(&file, writer, 90_000);
            println!("temp_store: {}", sql(&c, "PRAGMA temp_store=memory"));
            for time in ["first", "again"] {
                println!("VACUUM of 90 MB, {time}: {}", did(c.execute_batch("VACUUM")));
            }
            println!("rows: {}", sql(&c, "SELECT count(*), sum(length(b)) FROM t"));
        }
        _ => return false,
    }
    true
}

fn twice(c: &Connection, insert: &str) {
    c.execute_batch("CREATE TABLE t(b)").unwrap();
    for time in ["first", "again"] {
        println!("{time}: {}", did(c.execute_batch(insert)));
    }
    println!("rows: {}", sql(c, "SELECT count(*), sum(length(b)) FROM t"));
}

/// A file with so many rows of 1000 bytes, made by another process, so that this one begins afresh
fn filled(file: &Path, writer: &str, rows: u32) -> Connection {
    let mut other = Other::start(writer, file);
    other.must("CREATE TABLE t(b)");
    for _ in 0..rows / 10_000 {
        other.must("WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<10000) INSERT INTO t SELECT randomblob(1000) FROM n");
    }
    other.end();
    Connection::open(file).unwrap()
}
