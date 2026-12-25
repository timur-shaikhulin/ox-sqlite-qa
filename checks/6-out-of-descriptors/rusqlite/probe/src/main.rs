//! What a program sees when the system has no more descriptors for it.
//! args: a case `OPERATION_MODE`, a folder. For 0 to 11 descriptors left, one
//! after the other: a database is made, all other descriptors are used up, the
//! operation runs, they are given back, and the database is looked at. Printed:
//! what the operation said, in the order of the number left, each once.
use rusqlite::{Connection, Result};
use std::fs::File;
use std::path::Path;
use std::time::Instant;

fn mode(c: &Connection, m: &str) -> Result<()> {
    c.query_row(&format!("PRAGMA journal_mode={m}"), [], |_| Ok(()))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a[1] == "control_version" {
        let v = |s: &str| Connection::open_in_memory().unwrap().query_row(s, [], |r| r.get::<_, String>(0)).unwrap();
        return println!("{}", v("SELECT sqlite_source_id()"));
    }
    let (op, m) = a[1].rsplit_once('_').unwrap();
    let m = if m == "journal" { "delete" } else { m };
    let mut said: Vec<String> = Vec::new();
    let mut after: Vec<String> = Vec::new();
    for left in 0..12 {
        let d = Path::new(&a[2]).join(left.to_string());
        std::fs::create_dir_all(&d).unwrap();
        let (file, other, new) = (d.join("a.db"), d.join("b.db"), d.join("new.db"));
        for f in [&file, &other] {
            let c = Connection::open(f).unwrap();
            mode(&c, m).unwrap();
            c.execute_batch(
                "CREATE TABLE t(a INTEGER PRIMARY KEY, b UNIQUE);
                 WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2000) INSERT INTO t SELECT i, printf('%0500d', i) FROM n",
            )
            .unwrap();
        }
        let c = Connection::open(&file).unwrap();
        c.execute_batch("PRAGMA cache_size=10; PRAGMA temp_store=file").unwrap();
        if op != "first" {
            c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)).unwrap();
        }
        let mut full = Vec::new();
        while let Ok(f) = File::open("/dev/null") {
            full.push(f);
        }
        full.truncate(full.len().saturating_sub(left));
        let t = Instant::now();
        let r = match op {
            "first" => c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)).map(|_| ()),
            "write" => c.execute_batch("INSERT INTO t(b) VALUES('x')"),
            // (a statement journal, a sorter's file, a copy)
            "update" => c.execute_batch("BEGIN; UPDATE t SET b=b||'y'; COMMIT"),
            "sort" => c.query_row("SELECT count(*) FROM (SELECT a FROM t ORDER BY b||a LIMIT -1 OFFSET 1)", [], |r| r.get::<_, i64>(0)).map(|_| ()),
            "vacuum" => c.execute_batch("VACUUM"),
            "attach" => c.execute_batch(&format!("ATTACH '{}' AS o; INSERT INTO o.t(b) VALUES('x')", other.display())),
            "new" => Connection::open(&new).and_then(|n| {
                mode(&n, m)?;
                n.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES(1)")
            }),
            _ => panic!("no operation {op}"),
        };
        let s = t.elapsed().as_secs_f64();
        drop(full);
        let r = match r {
            Ok(()) => "ok".into(),
            Err(e) => e.to_string().replace(&d.display().to_string(), "DIR"),
        };
        let r = if s < 2.0 { r } else { format!("{r}, after seconds of waiting") };
        eprintln!("{op} {m}, {left} left: {r} ({s:.2} s)");
        if !said.contains(&r) {
            said.push(r);
        }
        // (with descriptors again the same connection goes on)
        let _ = c.execute_batch("ROLLBACK");
        let ok = |c: &Connection| c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).unwrap_or_else(|e| e.to_string());
        let end = match c.execute("INSERT INTO t(b) VALUES('z')", []) {
            Ok(n) => format!("{n} row, {}, {}", ok(&c), Connection::open(&other).map_or_else(|e| e.to_string(), |c| ok(&c))),
            Err(e) => e.to_string(),
        };
        if !after.contains(&end) {
            after.push(end);
        }
        drop(c);
        let _ = std::fs::remove_dir_all(&d);
    }
    println!("{}; afterwards: {}", said.join(" | "), after.join(" | "));
}
