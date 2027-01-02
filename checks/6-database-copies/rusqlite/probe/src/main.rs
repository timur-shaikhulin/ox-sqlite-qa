//! One program over rusqlite and ox-rusqlite: copies of a database by
//! `Backup`, `Connection::backup`, `Connection::restore`, `VACUUM INTO` and
//! `serialize`. `copies-probe CASE DIR [SEED]` prints the case's answer.
use rusqlite::backup::{Backup, Progress, StepResult};
use rusqlite::{params, Connection, Result};
use std::fmt::Write as _;
use std::time::{Duration, Instant};

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % n
    }
    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len() as u64) as usize]
    }
}

fn hash(s: &[u8]) -> u64 {
    s.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
}

fn top_memory_mb() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = s.lines().find(|l| l.starts_with("VmHWM")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse::<u64>().unwrap() / 1024
}

/// What a database holds, as text.
fn content(c: &Connection, db: &str) -> String {
    let mut out = String::new();
    for p in ["page_size", "page_count", "freelist_count", "auto_vacuum", "encoding", "user_version", "integrity_check"] {
        let v = c.query_row(&format!("PRAGMA {db}.{p}"), [], |r| r.get::<_, rusqlite::types::Value>(0));
        let _ = write!(out, "{p}={v:?} ");
    }
    let tables: Result<Vec<String>> = c
        .prepare(&format!("SELECT name FROM {db}.sqlite_schema WHERE type='table' ORDER BY name"))
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect());
    match tables {
        Ok(tables) => {
            for t in tables {
                let r = c.query_row(&format!("SELECT count(*), total(a), total(length(b)), group_concat(quote(substr(b,1,3)),'') FROM {db}.{t}"), [], |r| {
                    Ok(format!("{}:{}:{}:{:x}", r.get::<_, i64>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?, hash(r.get::<_, Option<String>>(3)?.unwrap_or_default().as_bytes())))
                });
                let _ = write!(out, "{t}={r:?} ");
            }
        }
        Err(e) => {
            let _ = write!(out, "tables: {e}");
        }
    }
    out
}

/// Opens a database of a random kind with random content: its connection, the
/// name it has there, and its file, if any.
fn database(r: &mut Rng, dir: &str, name: &str) -> Result<(Connection, &'static str, Option<String>)> {
    let file = (r.below(3) != 0).then(|| format!("{dir}/{name}.db"));
    let attached = r.below(4) == 0;
    let path = file.clone().unwrap_or(":memory:".into());
    let (c, db) = if attached {
        let c = Connection::open_in_memory()?;
        c.execute("ATTACH ? AS aux", [&path])?;
        (c, "aux")
    } else {
        (Connection::open(&path)?, "main")
    };
    c.busy_timeout(Duration::ZERO)?;
    let size = r.of(&[512, 1024, 4096, 4096, 4096, 8192, 65536]);
    let vacuum = r.of(&["none", "none", "full", "incremental"]);
    let encoding = r.of(&["UTF-8", "UTF-8", "UTF-16le"]);
    c.execute_batch(&format!("PRAGMA {db}.page_size={size}; PRAGMA {db}.auto_vacuum={vacuum}; PRAGMA encoding='{encoding}'"))?;
    if file.is_some() && r.below(2) == 0 {
        c.query_row(&format!("PRAGMA {db}.journal_mode=wal"), [], |_| Ok(()))?;
    }
    if r.below(6) != 0 {
        for t in 0..1 + r.below(3) {
            c.execute_batch(&format!("CREATE TABLE {db}.t{t}(a INTEGER PRIMARY KEY, b); CREATE INDEX {db}.i{t} ON t{t}(b)"))?;
            let (rows, len) = (r.below(300), 1 + r.below(900));
            c.execute(
                &format!("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<?1) INSERT INTO {db}.t{t} SELECT i, substr(hex(i*7919)||hex(zeroblob(?2)), 1, 1+i*31%?2) FROM n"),
                params![rows as i64, len as i64],
            )?;
        }
        c.execute_batch(&format!("PRAGMA {db}.user_version={}", r.below(1000)))?;
    }
    Ok((c, db, file))
}

/// One write to a source: its result.
fn change(r: &mut Rng, c: &Connection, db: &str) -> String {
    let a = r.below(400) as i64;
    let sql = match r.below(7) {
        0..=2 => format!("INSERT OR REPLACE INTO {db}.t0 VALUES({a}, hex(zeroblob({})))", r.below(3000)),
        3 => format!("DELETE FROM {db}.t0 WHERE a%7={}", a % 7),
        4 => format!("UPDATE {db}.t0 SET b=b||'x' WHERE a<{}", a / 8),
        5 => format!("CREATE TABLE IF NOT EXISTS {db}.n{}(a, b)", a % 3),
        _ => format!("PRAGMA {db}.user_version={a}"),
    };
    match c.execute_batch(&sql) {
        Ok(()) => "ok".into(),
        Err(e) => e.to_string(),
    }
}

/// A generated backup: steps of all sizes, writes to the source between them.
fn random_backup(seed: u64, dir: &str) -> Result<String> {
    let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    for _ in 0..4 {
        r.below(2);
    }
    let (from, from_db, from_file) = database(&mut r, dir, "from")?;
    let (mut to, to_db, to_file) = database(&mut r, dir, "to")?;
    let mut out = String::new();
    let other = match &from_file {
        Some(f) if r.below(2) == 0 => {
            let c = Connection::open(f)?;
            c.busy_timeout(Duration::ZERO)?;
            Some(c)
        }
        _ => None,
    };
    let begin = r.below(8) == 0;
    if begin {
        from.execute_batch("BEGIN")?;
    }
    {
        let b = match Backup::new_with_names(&from, from_db, &mut to, to_db) {
            Ok(b) => b,
            Err(e) => return Ok(format!("new: {e}")),
        };
        let top = r.of(&[2, 10, 60, 400]);
        for i in 0..40 {
            let n = if i == 39 || r.below(12) == 0 { -1 } else { r.below(top) as i32 };
            let s = b.step(n);
            let Progress { remaining, pagecount } = b.progress();
            let _ = write!(out, "step {n}: {s:?} {remaining}/{pagecount}; ");
            match s {
                Ok(StepResult::Done) | Err(_) => break,
                _ => {}
            }
            match r.below(6) {
                0 => {
                    let _ = write!(out, "own {}; ", change(&mut r, &from, from_db));
                }
                1 => {
                    if let Some(c) = &other {
                        let _ = write!(out, "other {}; ", change(&mut r, c, "main"));
                    }
                }
                _ => {}
            }
        }
    }
    if begin {
        let _ = write!(out, "commit {:?}; ", from.execute_batch("COMMIT").map_err(|e| e.to_string()));
    }
    let _ = write!(out, "from: {} to: {}", content(&from, from_db), content(&to, to_db));
    if to_db == "main" {
        if let Some(f) = to_file {
            drop(to);
            let c = Connection::open(f)?;
            let _ = write!(out, " again: {}", content(&c, "main"));
        }
    }
    Ok(out)
}

/// A file of about `mb` MiB, `rows` rows of 1 MiB.
fn large(path: &str, mb: u64) -> Result<()> {
    let c = Connection::open(path)?;
    c.execute_batch(&format!(
        "PRAGMA page_size=65536; PRAGMA journal_mode=off; PRAGMA synchronous=off; CREATE TABLE t(a INTEGER PRIMARY KEY, b);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<{mb}) INSERT INTO t SELECT i, zeroblob(1<<20) FROM n"
    ))
}

/// Copies the file FROM to the new file TO in one of the three ways.
fn copy(way: &str, from: &str, to: &str) -> Result<()> {
    let none = None::<fn(Progress)>;
    match way {
        "backup" => Connection::open(from)?.backup("main", to, none),
        "restore" => Connection::open(to)?.restore("main", from, none),
        "into" => Connection::open(from)?.execute("VACUUM INTO ?", [to]).map(|_| ()),
        _ => panic!("no way {way}"),
    }
}

/// Milliseconds of the fastest of three runs.
fn least(mut f: impl FnMut() -> Result<()>) -> Result<String> {
    let mut best = u128::MAX;
    for _ in 0..3 {
        let s = Instant::now();
        f()?;
        best = best.min(s.elapsed().as_millis());
    }
    Ok(best.to_string())
}

fn rows(c: &Connection) -> Result<()> {
    c.execute_batch(
        "PRAGMA synchronous=off; CREATE TABLE t(a INTEGER PRIMARY KEY, b, s TEXT);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<1500000)
         INSERT INTO t SELECT i, i*3.5, 'text of the row '||i||hex(zeroblob(60)) FROM n",
    )
}

fn answer(case: &str, dir: &str, seed: Option<u64>) -> Result<String> {
    let (from, to) = (format!("{dir}/from.db"), format!("{dir}/to.db"));
    let words: Vec<&str> = case.split('_').collect();
    match words[..] {
        ["control", "version"] => Connection::open_in_memory()?.query_row("SELECT sqlite_source_id()", [], |r| r.get(0)),
        // (what is left after each step: a statement that changes nothing is
        // no reason to begin again, one that does is)
        ["write", "between", "steps"] => {
            let (from, mut to) = (Connection::open_in_memory()?, Connection::open_in_memory()?);
            from.execute_batch("CREATE TABLE t(a,b); WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<400) INSERT INTO t SELECT i, zeroblob(900) FROM n")?;
            let (backup, mut out) = (Backup::new(&from, &mut to)?, String::new());
            for sql in ["", "UPDATE t SET b=1 WHERE a=-1", "DELETE FROM t WHERE a=-1", "BEGIN IMMEDIATE; COMMIT", "UPDATE t SET b=1 WHERE a=1"] {
                from.execute_batch(sql)?;
                let step = backup.step(20)?;
                let p = backup.progress();
                let _ = write!(out, "{sql:?}: {step:?} {} of {}; ", p.remaining, p.pagecount);
            }
            Ok(out)
        }
        // (each step in a BEGIN that has read nothing, after a write of the
        // source's own connection: no reason to begin again. After another
        // connection's write it is)
        ["step", "in", "begin", journal] => {
            let (from, other) = (Connection::open(format!("{dir}/a.db"))?, Connection::open(format!("{dir}/a.db"))?);
            let mut to = Connection::open_in_memory()?;
            from.execute_batch(&format!("PRAGMA journal_mode={}; CREATE TABLE t(a,b); WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<400) INSERT INTO t SELECT i, zeroblob(900) FROM n", if journal == "wal" { "WAL" } else { "DELETE" }))?;
            let (backup, mut out) = (Backup::new(&from, &mut to)?, String::new());
            let step = |by: &Connection, sql: &str| -> Result<(StepResult, String)> {
                by.execute_batch(sql)?;
                from.execute_batch("BEGIN")?;
                let step = backup.step(20)?;
                from.execute_batch("COMMIT")?;
                let p = backup.progress();
                Ok((step, format!("{step:?} {} of {}; ", p.remaining, p.pagecount)))
            };
            for (by, who, sql) in [(&from, "own", ""), (&from, "own", "UPDATE t SET b=1 WHERE a=1"), (&from, "own", "UPDATE t SET b=1 WHERE a=-1"), (&other, "other", "UPDATE t SET b=2 WHERE a=2")] {
                let _ = write!(out, "{who} {sql:?}: {}", step(by, sql)?.1);
            }
            let mut steps = 1;
            while steps < 100 && step(&from, "UPDATE t SET b=1 WHERE a=1")?.0 != StepResult::Done {
                steps += 1;
            }
            let _ = write!(out, "then a write before each step: {}", if steps < 100 { format!("done after {steps}") } else { "not done after 100".into() });
            Ok(out)
        }
        // (between two steps a transaction larger than the page cache, rolled
        // back, or one row that breaks a constraint. In WAL mode one may begin
        // again after it: only the end is told)
        [what @ ("rollback" | "constraint"), "between", "steps", journal] => {
            let (from, mut to) = (Connection::open(format!("{dir}/a.db"))?, Connection::open_in_memory()?);
            from.execute_batch(&format!("PRAGMA journal_mode={}; CREATE TABLE t(a INTEGER PRIMARY KEY,b); WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<2000) INSERT INTO t SELECT i, zeroblob(3000) FROM n", if journal == "wal" { "WAL" } else { "DELETE" }))?;
            let end = {
                let backup = Backup::new(&from, &mut to)?;
                backup.step(1000)?;
                if what == "rollback" {
                    from.execute_batch("BEGIN; UPDATE t SET b=zeroblob(3001); ROLLBACK")?;
                } else {
                    from.execute_batch("INSERT INTO t VALUES(5000,1),(1,1)").unwrap_err();
                }
                loop {
                    match backup.step(1000) {
                        Ok(StepResult::More) => {}
                        Ok(r) => break format!("{r:?}"),
                        Err(e) => break e.to_string(),
                    }
                }
            };
            Ok(format!("{end}, the copy is {}", if content(&to, "main") == content(&from, "main") { "the source" } else { "another" }))
        }
        ["random", "backup"] => {
            let one = |s: u64| -> Result<String> {
                let d = format!("{dir}/{s}");
                std::fs::create_dir_all(&d).unwrap();
                let r = random_backup(s, &d).unwrap_or_else(|e| format!("setup: {e}"));
                std::fs::remove_dir_all(&d).unwrap();
                Ok(r.replace(&d, "DIR"))
            };
            match seed {
                Some(s) => one(s),
                None => Ok((1..=400).map(|s| Ok(format!("{:08x}", hash(one(s)?.as_bytes()) as u32))).collect::<Result<Vec<_>>>()?.join(" ")),
            }
        }
        ["empty", "to", kind] => {
            // a source without pages, but with a page size
            let source = Connection::open_in_memory()?;
            let same = kind == "same";
            source.execute_batch(if same { "PRAGMA page_size=8192" } else { "PRAGMA page_size=1024" })?;
            let mut copy = if kind == "wal" { Connection::open(&to)? } else { Connection::open_in_memory()? };
            if kind == "wal" {
                copy.query_row("PRAGMA journal_mode=wal", [], |_| Ok(()))?;
            }
            if same {
                copy.execute_batch("PRAGMA page_size=8192")?;
            }
            copy.execute_batch("CREATE TABLE t0(a, b); INSERT INTO t0 VALUES(1, 'one')")?;
            let r = Backup::new(&source, &mut copy)?.step(-1).map_err(|e| e.to_string());
            Ok(format!("{r:?}, the destination: {}", content(&copy, "main")))
        }
        ["copy", way, mb] => {
            large(&from, mb.parse().unwrap())?;
            let r = copy(way, &from, &to);
            let copied = Connection::open(&to)?.query_row("SELECT count(*), total(length(b)) FROM t", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)));
            Ok(format!("{r:?}, the copy has (rows, bytes) {copied:?}"))
        }
        ["memory", way, mb] => {
            large(&from, mb.parse().unwrap())?;
            copy(way, &from, &to)?;
            Ok(top_memory_mb().to_string())
        }
        ["time", a, "to", b] => {
            let source = if a == "file" { Connection::open(&from)? } else { Connection::open_in_memory()? };
            rows(&source)?;
            least(|| {
                let _ = std::fs::remove_file(&to);
                let mut copy = if b == "file" { Connection::open(&to)? } else { Connection::open_in_memory()? };
                copy.execute_batch("PRAGMA synchronous=off")?;
                let b = Backup::new(&source, &mut copy)?;
                while b.step(1000)? != StepResult::Done {}
                Ok(())
            })
        }
        ["time", "into"] => {
            let source = Connection::open(&from)?;
            rows(&source)?;
            least(|| {
                let _ = std::fs::remove_file(&to);
                source.execute("VACUUM INTO ?", [&to]).map(|_| ())
            })
        }
        ["time", "serialize"] => {
            let mut source = Connection::open(&from)?;
            rows(&source)?;
            least(|| source.serialize("main").map(|d| assert!(!d.is_empty())))
        }
        ["time", "deserialize"] => {
            let mut source = Connection::open(&from)?;
            rows(&source)?;
            let bytes = source.serialize("main")?.to_vec();
            least(|| Connection::open_in_memory()?.deserialize_read_exact("main", &bytes[..], bytes.len(), false))
        }
        _ => panic!("no case {case}"),
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match answer(&a[1], &a[2], a.get(3).map(|s| s.parse().unwrap())) {
        Ok(s) => print!("{s}"),
        Err(e) => print!("setup: {e}"),
    }
}
