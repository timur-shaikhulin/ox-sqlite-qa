//! Threads. Every case has a fixed number of operations and prints only what
//! holds for SQLite whatever the schedule is.
use crate::util::*;
use rusqlite::backup::{Backup, Progress};
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, Result};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Instant;

type Readers = Vec<thread::JoinHandle<Result<()>>>;

/// Six readers which take turns so that one always reads: 30 ms for the three
/// rows, then a pause of 5 ms. A writer gets in only if new readers are kept
/// out while it waits.
fn readers(db: &str, stop: &Arc<AtomicBool>) -> Readers {
    (0..6)
        .map(|i| {
            let (db, stop) = (db.to_string(), stop.clone());
            thread::spawn(move || -> Result<()> {
                let c = open(&db)?;
                c.busy_timeout(ms(20_000))?;
                thread::sleep(ms(6 * i));
                while !stop.load(SeqCst) {
                    let mut stmt = c.prepare("SELECT id FROM t ORDER BY id LIMIT 3")?;
                    let mut rows = stmt.query([])?;
                    while rows.next()?.is_some() {
                        thread::sleep(ms(10));
                    }
                    drop(rows);
                    thread::sleep(ms(5));
                }
                Ok(())
            })
        })
        .collect()
}

fn end(stop: &AtomicBool, hs: Readers) -> String {
    stop.store(true, SeqCst);
    let mut errors: Vec<String> = Vec::new();
    for h in hs {
        if let Err(e) = joined(h) {
            errors.push(err(&e));
        }
    }
    errors.sort();
    errors.dedup();
    format!("reader_errors={errors:?}")
}

/// `op`, which needs the file for itself, four times beside the readers.
fn beside_readers(op: &str, dir: &str) -> Result<Option<String>> {
    let (db, other) = (format!("{dir}/a.db"), format!("{dir}/s.db"));
    let mut w = create(&db)?;
    let src = create(&other)?;
    w.busy_timeout(ms(1500))?;
    let stop = Arc::new(AtomicBool::new(false));
    let hs = readers(&db, &stop);
    thread::sleep(ms(100));
    let (mut good, mut bad) = (0, Vec::new());
    for _ in 0..4 {
        let start = Instant::now();
        let r = match op {
            "begin_exclusive" => batch(&w, "BEGIN EXCLUSIVE; COMMIT"),
            // (this one waits where the engine has begun to write)
            "insert" => batch(&w, "INSERT INTO t(x) VALUES('w')"),
            "vacuum" => batch(&w, "VACUUM"),
            "backup_into" => match Backup::new(&src, &mut w)?.step(-1) {
                Ok(rusqlite::backup::StepResult::Done) => "ok".to_string(),
                r => val(r),
            },
            "restore_into" => done(w.restore("main", &other, None::<fn(Progress)>)),
            _ => return Ok(None),
        };
        eprintln!("note: {} ms {r}", start.elapsed().as_millis());
        if r == "ok" {
            good += 1;
        } else {
            bad.push(r);
        }
        thread::sleep(ms(40));
    }
    bad.dedup();
    let e = end(&stop, hs);
    Ok(Some(format!("ok {good} of 4 {bad:?} {e}")))
}

/// Checkpoints beside the readers and a writer that never rests.
fn checkpoints(dir: &str) -> Result<String> {
    let db = format!("{dir}/a.db");
    let w = create_wal(&db)?;
    let stop = Arc::new(AtomicBool::new(false));
    let mut hs = readers(&db, &stop);
    let (path, s) = (db.clone(), stop.clone());
    hs.push(thread::spawn(move || -> Result<()> {
        let c = open(&path)?;
        c.busy_timeout(ms(20_000))?;
        c.execute_batch("PRAGMA synchronous=OFF; PRAGMA wal_autocheckpoint=0")?;
        while !s.load(SeqCst) {
            c.execute("UPDATE t SET x=x||'' WHERE id=2", [])?;
            thread::sleep(ms(1));
        }
        Ok(())
    }));
    w.busy_timeout(ms(1500))?;
    thread::sleep(ms(100));
    let mut good = 0;
    for _ in 0..4 {
        let start = Instant::now();
        let r = int(&w, "PRAGMA wal_checkpoint(TRUNCATE)");
        eprintln!("note: {} ms {r:?}", start.elapsed().as_millis());
        good += i32::from(matches!(r, Ok(0)));
        thread::sleep(ms(40));
    }
    let e = end(&stop, hs);
    Ok(format!("complete {good} of 4 {e}"))
}

/// Four threads, two with the file attached, write in three ways, each write
/// a transaction of its own with a short timeout, again while it is refused.
fn autocommit_writes(dir: &str, wal: bool) -> Result<String> {
    let db = format!("{dir}/a.db");
    let a = if wal { create_wal(&db)? } else { create(&db)? };
    a.execute_batch("INSERT INTO t VALUES(10,zeroblob(8))")?;
    let start = Arc::new(Barrier::new(4));
    let hs: Vec<_> = (0..4)
        .map(|i| {
            let (db, start) = (db.clone(), start.clone());
            thread::spawn(move || -> Result<i64> {
                let far = i % 2 == 1;
                let c = insist(|| opened(&db, far))?;
                let name = if far { "x" } else { "main" };
                insist(|| c.execute_batch(&format!("PRAGMA {name}.synchronous=OFF")))?;
                c.busy_timeout(ms(15))?;
                start.wait();
                let mut rows = 0;
                for n in 0..90 {
                    match n % 3 {
                        0 => {
                            rows += insist(|| c.execute("INSERT INTO t(x) VALUES('a')", []))?;
                        }
                        1 => {
                            // (to its end, which commits: `query_row` stops
                            // at the row and does not tell a refused commit)
                            insist(|| {
                                let mut stmt =
                                    c.prepare("INSERT INTO t(x) VALUES('r') RETURNING id")?;
                                let mut rows = stmt.query([])?;
                                while rows.next()?.is_some() {}
                                Ok(())
                            })?;
                            rows += 1;
                        }
                        _ => insist(|| {
                            let mut b = c.blob_open(name, "t", "x", 10, false)?;
                            b.write_at(&[i as u8; 8], 0)?;
                            b.close()
                        })?,
                    }
                }
                Ok(rows as i64)
            })
        })
        .collect();
    let mut told = 4;
    let mut errors = Vec::new();
    for h in hs {
        match joined(h) {
            Ok(n) => told += n,
            Err(e) => errors.push(err(&e)),
        }
    }
    let rows = int(&a, "SELECT count(*) FROM t")?;
    Ok(format!(
        "errors={errors:?} told={told} rows={rows} {}",
        text(&a, "PRAGMA integrity_check")
    ))
}

/// Time on the processor in ms, of this thread or of the process.
fn cpu(of: &str) -> i64 {
    let s = std::fs::read_to_string(format!("/proc/{of}/stat")).unwrap_or_default();
    let rest = s.rsplit_once(')').map_or("", |(_, r)| r);
    let f: Vec<i64> = rest
        .split_whitespace()
        .map(|x| x.parse().unwrap_or(0))
        .collect();
    // (fields 14 and 15 of the line, in hundredths of a second)
    f.get(11).unwrap_or(&0) * 10 + f.get(12).unwrap_or(&0) * 10
}

fn cpu_case(op: &str, dir: &str) -> Result<Option<String>> {
    let db = format!("{dir}/a.db");
    let c = create(&db)?;
    let of = if op == "line" { "self" } else { "thread-self" };
    let holder = open(&db)?;
    let before;
    let start;
    let r = match op {
        "lock" => {
            holder.execute_batch("BEGIN EXCLUSIVE")?;
            c.busy_timeout(ms(1000))?;
            before = cpu(of);
            start = Instant::now();
            count(&c)
        }
        "commit" => {
            begin_read(&holder)?;
            c.busy_timeout(ms(1000))?;
            before = cpu(of);
            start = Instant::now();
            batch(&c, "INSERT INTO t(x) VALUES('w')")
        }
        // eight threads read while a function of a ninth connection sleeps
        "line" => {
            holder.create_scalar_function("nap", 0, FunctionFlags::SQLITE_UTF8, |_| {
                thread::sleep(ms(1000));
                Ok(1)
            })?;
            let cs = (0..8).map(|_| open(&db)).collect::<Result<Vec<_>>>()?;
            before = cpu(of);
            start = Instant::now();
            let nap = thread::spawn(move || val(int(&holder, "SELECT nap()")));
            thread::sleep(ms(50));
            let hs: Vec<_> = cs
                .into_iter()
                .map(|c| thread::spawn(move || count(&c)))
                .collect();
            let mut all: Vec<String> = hs.into_iter().map(joined).collect();
            all.push(joined(nap));
            all.join(" ")
        }
        _ => return Ok(None),
    };
    let used = cpu(of) - before;
    eprintln!("note: cpu {used} ms in {} ms", start.elapsed().as_millis());
    Ok(Some(format!("{r} cpu_under_300_ms={}", used < 300)))
}

/// The longest of 200 short queries beside three threads with long ones.
fn short_beside_long(dir: &str) -> Result<String> {
    let db = format!("{dir}/a.db");
    let c = create_wal(&db)?;
    let stop = Arc::new(AtomicBool::new(false));
    let hs: Readers = (0..3)
        .map(|_| {
            let (db, stop) = (db.clone(), stop.clone());
            thread::spawn(move || -> Result<()> {
                let c = open(&db)?;
                while !stop.load(SeqCst) {
                    int(
                        &c,
                        "WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM s \
                         WHERE i<20000) SELECT count(*) FROM s, t WHERE t.id=1",
                    )?;
                }
                Ok(())
            })
        })
        .collect();
    let mut worst = 0;
    let mut good = 0;
    for _ in 0..200 {
        let start = Instant::now();
        good += i32::from(count(&c) == "3");
        worst = worst.max(start.elapsed().as_millis());
    }
    let e = end(&stop, hs);
    eprintln!("note: the longest {worst} ms");
    Ok(format!(
        "ok {good} of 200 longest_under_2_s={} {e}",
        worst < 2000
    ))
}

/// 40000 short queries by one thread, and by four of 10000 each.
fn turns(dir: &str) -> Result<String> {
    let db = format!("{dir}/a.db");
    create_wal(&db)?;
    let round = |threads: i64| -> Result<u128> {
        let start = Arc::new(Barrier::new(threads as usize + 1));
        let hs: Vec<_> = (0..threads)
            .map(|_| {
                let (db, start) = (db.clone(), start.clone());
                thread::spawn(move || -> Result<()> {
                    let c = open(&db)?;
                    count(&c);
                    let mut stmt = c.prepare("SELECT x FROM t WHERE id=?1")?;
                    start.wait();
                    for i in 0..40_000 / threads {
                        stmt.query_row([i % 3 + 1], |r| r.get::<_, String>(0))?;
                    }
                    Ok(())
                })
            })
            .collect();
        start.wait();
        let t = Instant::now();
        for h in hs {
            joined(h)?;
        }
        Ok(t.elapsed().as_millis())
    };
    let (mut one, mut four) = (u128::MAX, u128::MAX);
    for _ in 0..3 {
        one = one.min(round(1)?);
        four = four.min(round(4)?);
    }
    eprintln!("note: one thread {one} ms, four {four} ms");
    Ok(format!("four_within_5_times_one={}", four <= one * 5 + 50))
}

pub fn case(name: &str, dir: &str) -> Result<Option<String>> {
    if let Some(op) = name.strip_prefix("cpu_waits_") {
        return cpu_case(op, dir);
    }
    if let Some(op) = name.strip_prefix("threads_beside_readers_") {
        return beside_readers(op, dir);
    }
    let line = match name {
        "threads_checkpoints" => checkpoints(dir)?,
        "threads_autocommit_writes" => autocommit_writes(dir, false)?,
        "threads_autocommit_writes_wal" => autocommit_writes(dir, true)?,
        "threads_short_beside_long" => short_beside_long(dir)?,
        "threads_cost_of_turns" => turns(dir)?,
        _ => return Ok(None),
    };
    Ok(Some(line))
}
