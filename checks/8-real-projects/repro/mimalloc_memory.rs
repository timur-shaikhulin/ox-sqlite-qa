//! With mimalloc as the global allocator: one database in memory and 20 connections to a file,
//! which write and read. Built with LIMIT_MB=N, it says whether the process stayed below N MB of
//! real memory, and stops at the first connection that is over, before the machine is out of it.
use rusqlite::{Connection, Result};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// The most real memory the process has had, in MB.
fn peak() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    let l = s.lines().find(|l| l.starts_with("VmHWM:")).unwrap();
    l.split_whitespace().nth(1).unwrap().parse::<u64>().unwrap() / 1024
}

fn check(after: &str) {
    if let Some(limit) = option_env!("LIMIT_MB") {
        if peak() >= limit.parse().unwrap() {
            println!("{after}: {limit} MB of real memory or more");
            std::process::exit(1);
        }
    }
}

fn main() -> Result<()> {
    let m = Connection::open_in_memory()?;
    check("a database in memory");
    m.execute_batch("CREATE TABLE t(a INTEGER PRIMARY KEY, b TEXT)")?;
    let mut all = Vec::new();
    for i in 0..20 {
        let c = Connection::open("a.db")?;
        c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS t(a INTEGER PRIMARY KEY, b TEXT)")?;
        all.push(c);
        check(&format!("connection {}", i + 1));
    }
    for (i, c) in all.iter().chain([&m]).enumerate() {
        for n in 0..50 {
            c.execute("INSERT INTO t(b) VALUES (?1)", [format!("{i}-{n}-{}", "x".repeat(1000))])?;
        }
        check(&format!("writes of connection {}", i + 1));
    }
    let of = |c: &Connection| c.query_row("SELECT count(*), sum(length(b)) FROM t", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)));
    for c in &all {
        assert_eq!(of(c)?, of(&all[0])?);
    }
    println!("file {:?}, memory {:?}", of(&all[0])?, of(&m)?);
    println!("integrity_check: {}", all[0].query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))?);
    check("reads");
    println!("done");
    Ok(())
}
