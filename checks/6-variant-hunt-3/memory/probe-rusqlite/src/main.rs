//! collation_needed through rusqlite's API: `collation-probe CASE N`.
//! Prints RESULT <TAB> nanoseconds per call <TAB> calls done.
use rusqlite::{Connection, Result};
use std::time::{Duration, Instant};

const MISSING: &str = "SELECT 'a' = 'b' COLLATE nosuch";

fn registers_nothing(_: &Connection, _: &str) -> Result<()> {
    Ok(())
}

fn registers(c: &Connection, name: &str) -> Result<()> {
    c.create_collation(name, |a: &str, b: &str| b.cmp(a))
}

/// An in-memory database with `rows` rows of 10 MB.
fn database(rows: usize) -> Result<Connection> {
    let c = Connection::open_in_memory()?;
    c.execute_batch("CREATE TABLE t(x)")?;
    for _ in 0..rows {
        c.execute("INSERT INTO t VALUES (zeroblob(10000000))", [])?;
    }
    Ok(c)
}

/// Up to n prepares of a statement whose collation nobody has; no more once
/// 15 seconds have passed.
fn failing_prepares(rows: usize, n: u32, callback: bool) -> Result<(String, u128, u32)> {
    let c = database(rows)?;
    if callback {
        c.collation_needed(registers_nothing)?;
    }
    let (mut done, mut failed) = (0, 0);
    let start = Instant::now();
    while done < n && start.elapsed() < Duration::from_secs(15) {
        failed += c.prepare(MISSING).is_err() as u32;
        done += 1;
    }
    let each = start.elapsed().as_nanos() / done as u128;
    Ok((format!("all_failed={}", failed == done), each, done))
}

/// The callback adds the collation (the other way round), the statement uses it.
fn registered(rows: usize) -> Result<(String, u128, u32)> {
    let c = database(rows)?;
    c.collation_needed(registers)?;
    let less = |c: &Connection| -> String {
        match c.query_row("SELECT 'a' < 'b' COLLATE turned", [], |r| {
            r.get::<_, i64>(0)
        }) {
            Ok(v) => v.to_string(),
            Err(e) => format!("err({e})"),
        }
    };
    let (first, second) = (less(&c), less(&c));
    let rows: i64 = c.query_row("SELECT count(*) FROM t", [], |r| r.get(0))?;
    Ok((format!("first={first} second={second} rows={rows}"), 0, 1))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n: u32 = a[2].parse().expect("a number");
    let r = match a[1].as_str() {
        "collation_needed_empty_db_speed" => failing_prepares(0, n, true),
        "collation_needed_100mb_db_speed" => failing_prepares(10, n, true),
        "no_callback_100mb_db_speed" => failing_prepares(10, n, false),
        "collation_needed_registers_300mb" => registered(30),
        "collation_needed_registers_420mb" => registered(42),
        _ => {
            eprintln!("unknown case {}", a[1]);
            std::process::exit(2);
        }
    };
    match r {
        Ok((s, each, done)) => println!("{s}\t{each}\t{done}"),
        Err(e) => {
            eprintln!("a step that is not under test failed: {e}");
            std::process::exit(3);
        }
    }
}
