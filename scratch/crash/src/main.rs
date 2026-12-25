//! make DIR | write DIR | read DIR | drive WRITER READER KIND ROUNDS
use rusqlite::Connection;
use std::{io::Write, path::Path, process::{Command, Stdio}, time::{Duration, Instant}};
const DBS: [&str; 5] = ["a", "b", "c", "d", "e"];
fn file(dir: &str, db: &str) -> String { Path::new(dir).join(format!("{db}.db")).to_str().unwrap().to_owned() }
fn read(dir: &str, db: &str) -> rusqlite::Result<String> {
    let c = Connection::open(file(dir, db))?;
    c.busy_timeout(Duration::from_secs(5))?;
    let v: String = c.query_row("SELECT group_concat(DISTINCT v) FROM t", [], |r| r.get(0))?;
    let ok: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    Ok(if ok == "ok" { v } else { format!("{v} DAMAGED") })
}
fn left(dir: &str) -> Vec<String> {
    let mut l: Vec<_> = std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| !n.ends_with(".db")).collect();
    l.sort();
    l
}
fn run(exe: &str, mode: &str, dir: &str) -> String {
    let o = Command::new(exe).args([mode, dir]).output().unwrap();
    format!("{}{}", String::from_utf8_lossy(&o.stdout), if o.status.success() { "" } else { "FAILED " }).trim().to_owned()
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a[1].as_str() {
        "make" => for db in DBS {
            let c = Connection::open(file(&a[2], db)).unwrap();
            c.execute_batch("CREATE TABLE t(i INTEGER PRIMARY KEY, v, b); WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<1500) INSERT INTO t SELECT i, 0, zeroblob(1500) FROM n").unwrap();
        },
        "write" => {
            let c = Connection::open(file(&a[2], "a")).unwrap();
            for db in &DBS[1..] { c.execute(&format!("ATTACH ?1 AS {db}"), [file(&a[2], db)]).unwrap(); }
            c.execute_batch("BEGIN").unwrap();
            for (db, n) in DBS.iter().zip(["main", "b", "c", "d", "e"]) { let _ = db; c.execute(&format!("UPDATE {n}.t SET v = 1"), []).unwrap(); }
            c.execute_batch("COMMIT").unwrap();
            println!("COMMITTED"); std::io::stdout().flush().unwrap();
            std::thread::sleep(Duration::from_secs(20));
        }
        "zone" => {
            let c = Connection::open_in_memory().unwrap();
            let v: String = c.query_row("SELECT group_concat(datetime(value, 'localtime'), ' | ') FROM json_each('[\"2026-01-15 00:00\",\"2026-03-08 06:59\",\"2026-03-08 07:00\",\"2026-07-15 00:00\",\"2026-10-03 15:29\",\"2026-10-03 15:30\",\"2026-10-25 01:00\"]')", [], |r| r.get(0)).unwrap();
            println!("{v}");
        }
        "read" => println!("{}", DBS.map(|db| read(&a[2], db).unwrap_or_else(|e| format!("<{e}>"))).join(" ")),
        "drive" => {
            let (writer, reader, kind, rounds) = (&a[2], &a[3], &a[4], a[5].parse::<u64>().unwrap());
            let mut seen = std::collections::BTreeMap::<String, u32>::new();
            for i in 0..rounds {
                let d = std::env::current_dir().unwrap().join(format!("crash-{}", std::process::id()));
                let _ = std::fs::remove_dir_all(&d);
                std::fs::create_dir(&d).unwrap();
                let dir = d.to_str().unwrap();
                assert_eq!(run(writer, "make", dir), "");
                let mut w = Command::new(writer).args(["write", dir]).stdout(Stdio::null()).spawn().unwrap();
                let (start, mut there) = (Instant::now(), false);
                loop {
                    let now = left(dir).iter().any(|n| n.contains("-mj"));
                    if kind == "during" && now { std::thread::sleep(Duration::from_millis(i * 3 % 40)); break }
                    if kind == "after" && there && !now { break }
                    there |= now;
                    if start.elapsed().as_secs() > 15 { break }
                }
                w.kill().unwrap();
                w.wait().unwrap();
                std::thread::sleep(Duration::from_millis(50));
                let l = left(dir);
                let journals = l.iter().filter(|n| n.ends_with("-journal")).count();
                let name = DBS.iter().find_map(|db| {
                    let j = d.join(format!("{db}.db-journal"));
                    let b = std::fs::read(&j).ok().or_else(|| std::fs::read_dir(&j).ok()?.find_map(|e| std::fs::read(e.ok()?.path()).ok()))?;
                    let end = b.windows(3).rposition(|w| w == b"-mj")?;
                    let start = b[..end].iter().rposition(|c| *c < 32).map_or(0, |p| p + 1);
                    Some(String::from_utf8_lossy(&b[start..end]).chars().take(4).collect::<String>())
                });
                let first = run(reader, "read", dir);
                let same = ["0 0 0 0 0", "1 1 1 1 1"].contains(&first.as_str());
                let mut line = format!("super-journal {}, journals {}, its name {:<8} -> {}", if l.iter().any(|n| n.contains("-mj")) { "there" } else { "gone " }, if journals > 0 { "left" } else { "none" }, name.unwrap_or("-".into()), if same { first } else { format!("NOT ONE STATE: {first}") });
                if !same { line += &format!(" | then the writer: {} | then the reader: {}", run(writer, "read", dir), run(reader, "read", dir)); }
                *seen.entry(line).or_default() += 1;
                let _ = std::fs::remove_dir_all(&d);
            }
            for (l, n) in seen { println!("{n:3} x {l}"); }
        }
        _ => panic!(),
    }
}
