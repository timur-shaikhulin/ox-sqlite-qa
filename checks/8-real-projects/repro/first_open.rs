// Two threads open a new database at the same time, the way msime opens its journal: WAL, a schema
// with IF NOT EXISTS, then a savepoint that reads the schema and writes when a table is missing.
// Another connection's commit between that read and the write is SQLITE_BUSY_SNAPSHOT (517).
use rusqlite::{Connection, Error};
use std::io::Write;
use std::sync::{Barrier, Mutex};
use std::time::{Duration, Instant};

fn exists(c: &Connection) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='state')", [], |r| r.get(0))
}
fn open(path: &str) -> Result<Connection, (&'static str, Error)> {
    let c = Connection::open(path).map_err(|e| ("open", e))?;
    c.busy_timeout(Duration::from_secs(5)).map_err(|e| ("timeout", e))?;
    let _ = c.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()));
    let _ = c.execute_batch("PRAGMA synchronous=NORMAL");
    for t in 0..8 {
        c.execute_batch(&format!("CREATE TABLE IF NOT EXISTS t{t}(k TEXT PRIMARY KEY, v TEXT)")).map_err(|e| ("schema", e))?;
    }
    if !exists(&c).map_err(|e| ("exists", e))? {
        c.execute_batch("SAVEPOINT s").map_err(|e| ("savepoint", e))?;
        let r = (|| {
            if !exists(&c)? { c.execute_batch("CREATE TABLE state(k TEXT PRIMARY KEY, v TEXT)")?; }
            c.execute_batch("RELEASE s")
        })();
        if let Err(e) = r {
            let _ = c.execute_batch("ROLLBACK TO s; RELEASE s");
            return Err(("write in the savepoint", e));
        }
    }
    c.execute_batch("PRAGMA user_version=4").map_err(|e| ("user_version", e))?;
    Ok(c)
}
/// The same without chance: the other connection commits (or holds the lock) between the read and the write.
fn ordered() {
    let a = Connection::open("o.db").unwrap();
    a.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(())).unwrap();
    let b = Connection::open("o.db").unwrap();
    for held in [false, true] {
        a.execute_batch("SAVEPOINT s").unwrap();
        println!("exists: {:?}", exists(&a));
        b.execute_batch("BEGIN IMMEDIATE; PRAGMA user_version=4").unwrap();
        if !held { b.execute_batch("COMMIT").unwrap(); }
        a.busy_timeout(Duration::from_millis(100)).unwrap();
        println!("other {}: {:?}", if held { "holds the lock" } else { "has committed" }, a.execute_batch("CREATE TABLE state(k TEXT)"));
        a.execute_batch("ROLLBACK TO s; RELEASE s").unwrap();
        if held { b.execute_batch("COMMIT").unwrap(); }
    }
}
fn main() {
    let begin = Instant::now();
    let found: Mutex<std::collections::BTreeMap<String, u32>> = Mutex::default();
    let mut rounds = 0;
    while begin.elapsed() < Duration::from_secs(40) {
        rounds += 1;
        let path = format!("j{rounds}.db");
        let b = Barrier::new(2);
        std::thread::scope(|s| for _ in 0..2 {
            s.spawn(|| {
                b.wait();
                let r = open(&path);
                if let Err((place, e)) = &r {
                    let code = match e { Error::SqliteFailure(f, _) => f.extended_code, _ => -1 };
                    *found.lock().unwrap().entry(format!("{place}: {code}")).or_default() += 1;
                }
                b.wait();
            });
        });
        for x in ["", "-wal", "-shm"] { let _ = std::fs::remove_file(format!("{path}{x}")); }
    }
    let found = found.into_inner().unwrap();
    ordered();
    let exe = std::env::current_exe().unwrap();
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open("/tmp/first-open.log").unwrap();
    writeln!(log, "{}: {rounds} rounds, {found:?}", if exe.to_string_lossy().contains("target-orig") { "original" } else { "ox-sqlite" }).unwrap();
}
