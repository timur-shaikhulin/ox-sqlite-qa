//! The locks SQLite keeps while a call waits for another one, what it lets
//! others do meanwhile, and how often it asks the busy handler.
use crate::util::*;
use rusqlite::backup::{Backup, Progress};
use rusqlite::wal::CheckpointMode;
use rusqlite::{Connection, Result};

/// `w` waits for `reader`. The first time its handler is asked, `other` does
/// `what`; the second time the reader ends.
fn watch(
    w: &mut Connection,
    reader: Connection,
    other: Connection,
    log: &Log,
    what: fn(&Connection) -> String,
) -> Result<()> {
    let log = log.clone();
    w.busy_handler(Some(move |n: i32| {
        match n {
            0 => log.push(what(&other)),
            1 => log.push(format!("reader_ends={}", batch(&reader, "COMMIT"))),
            _ => log.push(n),
        }
        n < 6
    }))
}

fn read_and_write(c: &Connection) -> String {
    let read = count(c);
    let write = batch(c, "BEGIN IMMEDIATE");
    if write == "ok" {
        let _ = c.execute_batch("ROLLBACK");
    }
    format!("reads={read} begins_to_write={write}")
}

fn inserts(c: &Connection) -> String {
    format!(
        "inserts={}",
        done(c.execute("INSERT INTO t(x) VALUES('other')", []))
    )
}

/// Calls that wait for an exclusive lock, which SQLite does with the lock
/// that lets no new reader in and no other writer.
fn exclusive(op: &str, dir: &str, by_attach: bool) -> Result<Option<String>> {
    let (db, other) = (format!("{dir}/a.db"), format!("{dir}/s.db"));
    let mut w = create(&db)?;
    let s = create(&other)?;
    s.execute_batch("INSERT INTO t(x) VALUES('s'),('s')")?;
    let log = Log::default();
    let reader = reading(&db, by_attach)?;
    let p = opened(&db, by_attach)?;
    int(&p, "SELECT count(*) FROM t")?;
    watch(&mut w, reader, p, &log, read_and_write)?;
    let r = match op {
        "begin_exclusive" => {
            let r = batch(&w, "BEGIN EXCLUSIVE");
            format!("{r} commit={}", batch(&w, "COMMIT"))
        }
        "vacuum" => batch(&w, "VACUUM"),
        "journal_mode_wal" => text(&w, "PRAGMA journal_mode=WAL"),
        "backup_into" => val(Backup::new(&s, &mut w)?.step(-1)),
        "restore_into" => done(w.restore("main", &other, None::<fn(Progress)>)),
        _ => return Ok(None),
    };
    let log = log.take();
    Ok(Some(format!("{r} {log} rows={}", count(&w))))
}

/// Checkpoints that wait for a reader, which SQLite does with the lock of the
/// log's writer.
fn checkpoint(op: &str, dir: &str, by_attach: bool) -> Result<Option<String>> {
    let db = format!("{dir}/a.db");
    let mut w = create_wal(&db)?;
    let reader = reading(&db, by_attach)?;
    w.execute_batch("INSERT INTO t(x) VALUES('w')")?;
    let p = opened(&db, by_attach)?;
    int(&p, "SELECT count(*) FROM t")?;
    let log = Log::default();
    watch(&mut w, reader, p, &log, inserts)?;
    let mode = |m| val(w.wal_checkpoint_v2(Some("main"), m));
    let r = match op {
        "full" => mode(CheckpointMode::FULL),
        "restart" => mode(CheckpointMode::RESTART),
        "truncate" => mode(CheckpointMode::TRUNCATE),
        "pragma" => val(w.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })),
        _ => return Ok(None),
    };
    let log = log.take();
    Ok(Some(format!("{r} {log} rows={}", count(&w))))
}

/// W's COMMIT is refused, for a reader. It keeps the lock that lets no new
/// reader in; another connection tries to read by `op`. Then the first reader
/// ends, and W commits. `far`: W has the file attached and the others have it
/// as their main database; else the other way round.
fn pending(op: &str, dir: &str, far: bool) -> Result<Option<String>> {
    let db = format!("{dir}/b.db");
    create(&db)?;
    let w = opened(&db, far)?;
    int(&w, "SELECT count(*) FROM t")?;
    let first = reading(&db, !far)?;
    let mut r = opened(&db, !far)?;
    if op != "fresh_prepare" {
        int(&r, "SELECT count(*) FROM t")?;
    }
    let name = if far { "main" } else { "x" };
    let refused = batch(&w, "BEGIN; INSERT INTO t(x) VALUES('w'); COMMIT");
    let then = || format!("{} {}", batch(&first, "COMMIT"), batch(&w, "COMMIT"));
    let (o, t) = match op {
        "select" => {
            r.execute_batch("BEGIN")?;
            (count(&r), then())
        }
        "fresh_prepare" => (done(r.prepare("SELECT count(*) FROM t")), then()),
        "cursor" => {
            let mut stmt = r.prepare("SELECT id FROM t ORDER BY id")?;
            let mut rows = stmt.query([])?;
            let o = match rows.next() {
                Ok(Some(row)) => val(row.get::<_, i64>(0)),
                Ok(None) => "none".to_string(),
                Err(e) => err(&e),
            };
            (o, then())
        }
        "blob" => {
            let b = r.blob_open(name, "t", "x", 1, true);
            let o = match &b {
                Ok(b) => format!("size {}", b.size()),
                Err(e) => err(e),
            };
            (o, then())
        }
        "user_version" => {
            let o = val(int(&r, &format!("PRAGMA {name}.user_version")));
            (o, then())
        }
        "serialize" => {
            let o = val(r.serialize(name).map(|d| d.len()));
            (o, then())
        }
        "backup_source" => {
            let mut m = open(":memory:")?;
            let o = val(Backup::new_with_names(&r, name, &mut m, "main")?.step(1));
            (o, then())
        }
        _ => return Ok(None),
    };
    drop(r);
    let last = if w.is_autocommit() {
        "committed".to_string()
    } else {
        format!("open, again {}", batch(&w, "COMMIT"))
    };
    Ok(Some(format!(
        "refused={refused} reader={o} then={t} {last} rows={}",
        count(&w)
    )))
}

pub fn case(name: &str, dir: &str) -> Result<Option<String>> {
    let (op, by_attach) = match name.strip_suffix("_attached") {
        Some(op) => (op, true),
        None => (name, false),
    };
    if let Some(op) = op.strip_prefix("keeps_checkpoint_") {
        return checkpoint(op, dir, by_attach);
    }
    if let Some(op) = op.strip_prefix("keeps_") {
        return exclusive(op, dir, by_attach);
    }
    if let Some(op) = name.strip_prefix("pending_far_") {
        return pending(op, dir, true);
    }
    if let Some(op) = name.strip_prefix("pending_near_") {
        return pending(op, dir, false);
    }
    let db = format!("{dir}/a.db");
    let log = Log::default();
    let line = match name {
        "control_version" => text(&open(":memory:")?, "SELECT sqlite_version()"),
        // the plain wait: an insert until a reader ends
        "control_insert_waits" => {
            let mut w = create(&db)?;
            let reader = reading(&db, false)?;
            let l = log.clone();
            w.busy_handler(Some(move |n: i32| {
                l.push(n);
                n < 2 || (n == 2 && reader.execute_batch("COMMIT").is_ok())
            }))?;
            let r = batch(&w, "INSERT INTO t(x) VALUES('w')");
            format!("{r} {} rows={}", log.take(), count(&w))
        }
        // The handler of Y has said no: is it asked again in the same call?
        // Y reads a file whose writer W waits to commit, from W's handler.
        "handler_again_after_no" | "handler_again_after_no_insert" => {
            let mut w = create(&db)?;
            let mut y = open(&format!("{dir}/c.db"))?;
            attach(&y, &db, "b")?;
            int(&y, "SELECT count(*) FROM b.t")?;
            let l = log.clone();
            y.busy_handler(Some(move |n: i32| {
                l.push(n);
                n < 2
            }))?;
            let reader = reading(&db, false)?;
            let l = log.clone();
            let write = name.ends_with("insert");
            w.busy_handler(Some(move |n: i32| {
                if n == 0 {
                    let o = if write {
                        batch(&y, "INSERT INTO b.t(x) VALUES('y')")
                    } else {
                        val(int(&y, "SELECT count(*) FROM b.t"))
                    };
                    l.push(o);
                } else {
                    l.push(batch(&reader, "COMMIT"));
                }
                n < 2
            }))?;
            let r = batch(&w, "BEGIN; INSERT INTO t(x) VALUES('w'); COMMIT");
            format!("{} {r} rows={}", log.take(), count(&w))
        }
        // the handler's calls in each of three refused steps of one backup
        "backup_source_calls" | "backup_destination_calls" => {
            let mut c = create(&db)?;
            let holder = open(&db)?;
            holder.execute_batch("BEGIN EXCLUSIVE")?;
            let l = log.clone();
            c.busy_handler(Some(move |n: i32| {
                l.push(n);
                n < 2
            }))?;
            let mut other = open(":memory:")?;
            other.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x)")?;
            let b = if name == "backup_source_calls" {
                Backup::new(&c, &mut other)?
            } else {
                Backup::new(&other, &mut c)?
            };
            let mut out = Vec::new();
            for _ in 0..3 {
                out.push(val(b.step(-1)));
                out.push(log.take());
            }
            holder.execute_batch("ROLLBACK")?;
            out.push(val(b.step(-1)));
            out.push(log.take());
            out.join(" ")
        }
        "restore_into_locked_calls" => {
            let mut c = create(&db)?;
            let other = format!("{dir}/s.db");
            create(&other)?;
            let holder = open(&db)?;
            holder.execute_batch("BEGIN IMMEDIATE")?;
            let l = log.clone();
            c.busy_handler(Some(move |n: i32| {
                l.push(n);
                n < 2
            }))?;
            let r = done(c.restore("main", &other, None::<fn(Progress)>));
            format!("{r} {}", log.take())
        }
        // `restore` opens the locked source with the usual timeout of 5 s
        "restore_from_locked_in_time" => {
            let mut c = create(&db)?;
            let other = format!("{dir}/s.db");
            let holder = create(&other)?;
            holder.execute_batch("BEGIN EXCLUSIVE")?;
            let start = std::time::Instant::now();
            let r = done(c.restore("main", &other, None::<fn(Progress)>));
            let t = start.elapsed();
            eprintln!("note: {} ms", t.as_millis());
            format!("{r} under_9_s={}", t.as_secs() < 9)
        }
        // a statement that waits twice, to begin its write and to commit as
        // it is reset: SQLite goes on counting
        "returning_calls_counted_on" | "blob_calls_counted_on" => {
            let mut w = create(&db)?;
            w.execute_batch("UPDATE t SET x=zeroblob(8) WHERE id=1")?;
            let reader = reading(&db, false)?;
            let writer = open(&db)?;
            writer.execute_batch("BEGIN IMMEDIATE")?;
            let l = log.clone();
            let mut calls = 0;
            w.busy_handler(Some(move |n: i32| {
                l.push(n);
                calls += 1;
                match calls {
                    3 => l.push(batch(&writer, "ROLLBACK")),
                    5 => l.push(batch(&reader, "COMMIT")),
                    _ => (),
                }
                calls < 9
            }))?;
            let r = if name.starts_with("blob") {
                match w.blob_open("main", "t", "x", 1, false) {
                    Ok(mut b) => {
                        let r = done(b.write_at(b"12345678", 0));
                        log.push("written");
                        format!("{r} {}", done(b.close()))
                    }
                    Err(e) => err(&e),
                }
            } else {
                val(int(&w, "INSERT INTO t(x) VALUES('w') RETURNING id"))
            };
            format!("{r} {} rows={}", log.take(), count(&w))
        }
        // two files with a reader each, which end at different calls
        "checkpoint_all_waits_twice" | "checkpoint_all_second_refused" => {
            let mut w = create_wal(&db)?;
            let other = format!("{dir}/b.db");
            create_wal(&other)?;
            attach(&w, &other, "b")?;
            let (r1, r2) = (reading(&db, false)?, reading(&other, false)?);
            w.execute_batch(
                "INSERT INTO main.t(x) VALUES('w'); INSERT INTO b.t(x) VALUES('w'),('w')",
            )?;
            let l = log.clone();
            let both = name == "checkpoint_all_waits_twice";
            w.busy_handler(Some(move |n: i32| {
                l.push(n);
                match n {
                    1 => l.push(batch(&r1, "COMMIT")),
                    3 if both => l.push(batch(&r2, "COMMIT")),
                    _ => (),
                }
                n < 5
            }))?;
            let r = val(w.wal_checkpoint_v2(None::<&str>, CheckpointMode::TRUNCATE));
            let len =
                |p: &str| std::fs::metadata(format!("{p}-wal")).map_or(-1, |m| m.len() as i64);
            format!("{r} {} logs={} {}", log.take(), len(&db), len(&other))
        }
        _ => return Ok(None),
    };
    Ok(Some(line))
}
