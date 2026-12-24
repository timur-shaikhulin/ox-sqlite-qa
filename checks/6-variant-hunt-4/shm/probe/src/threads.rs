//! Threads whose connections belong to two instances (one with the file as
//! main database, one with it attached). Every case has a fixed number of
//! operations and prints only what must hold whatever the schedule was.
use crate::util::*;
use rusqlite::wal::CheckpointMode;
use rusqlite::{Connection, Result};
use std::sync::{Arc, Barrier};
use std::thread;

const CHECK: &str = "PRAGMA integrity_check";
const PATIENT: u64 = 40_000;

/// A connection for a thread: even ones open the file, odd ones attach it.
fn side(db: &str, i: i64) -> Result<Connection> {
    let c = if i % 2 == 0 {
        open(db)?
    } else {
        open(":memory:")?
    };
    c.busy_timeout(ms(PATIENT))?;
    if i % 2 != 0 {
        insist(|| attach(&c, db, "x"))?;
        insist(|| c.execute_batch("PRAGMA x.synchronous=OFF"))?;
    } else {
        insist(|| c.execute_batch("PRAGMA synchronous=OFF"))?;
    }
    Ok(c)
}

/// Runs `f(i)` in `n` threads that start together; its errors in one text.
fn all<F>(n: i64, f: F) -> String
where
    F: Fn(i64) -> Result<()> + Send + Sync + 'static,
{
    let f = Arc::new(f);
    let start = Arc::new(Barrier::new(n as usize));
    let mut hs = Vec::new();
    for i in 0..n {
        let (f, start) = (f.clone(), start.clone());
        hs.push(thread::spawn(move || {
            start.wait();
            f(i)
        }));
    }
    let mut errors: Vec<String> = Vec::new();
    for h in hs {
        if let Err(e) = joined(h) {
            errors.push(err(&e));
        }
    }
    errors.sort();
    errors.dedup();
    format!("errors={errors:?}")
}

fn counted(db: &str) -> Result<String> {
    let db = db.to_string();
    Ok(all(4, move |i| {
        let c = side(&db, i)?;
        for _ in 0..250 {
            insist(|| c.execute_batch("BEGIN IMMEDIATE"))?;
            let n = int(&c, "SELECT n FROM k")?;
            c.execute("UPDATE k SET n=?1", [n + 1])?;
            insist(|| c.execute_batch("COMMIT"))?;
        }
        Ok(())
    }))
}

pub fn case(name: &str, db: &str) -> Result<Option<String>> {
    let line = match name {
        // a lost update shows as a smaller number
        "threads_counter_wal" | "threads_counter_journal" => {
            let a = if name.ends_with("wal") {
                create_wal(db)?
            } else {
                create(db)?
            };
            a.execute_batch("CREATE TABLE k(n); INSERT INTO k VALUES(0)")?;
            let e = counted(db)?;
            format!(
                "{e} n={} {}",
                val(int(&a, "SELECT n FROM k")),
                text(&a, CHECK)
            )
        }
        // both rows change in one transaction: every reader sees the sum
        "threads_sum_is_constant" => {
            let a = create_wal(db)?;
            a.execute_batch(
                "CREATE TABLE k(id INTEGER PRIMARY KEY, n, pad); \
                 INSERT INTO k VALUES(1,500,zeroblob(5000)),(2,500,zeroblob(5000))",
            )?;
            let wrong = counter();
            let (w, file) = (wrong.clone(), db.to_string());
            let e = all(4, move |i| {
                let c = side(&file, i)?;
                for j in 0..400i64 {
                    if i < 2 {
                        let d = j % 7 - 3;
                        insist(|| c.execute_batch("BEGIN IMMEDIATE"))?;
                        c.execute("UPDATE k SET n=n+?1 WHERE id=1", [d])?;
                        c.execute("UPDATE k SET n=n-?1 WHERE id=2", [d])?;
                        c.execute_batch("COMMIT")?;
                    } else {
                        for _ in 0..3 {
                            if insist(|| int(&c, "SELECT sum(n) FROM k"))? != 1000 {
                                add(&w);
                            }
                        }
                    }
                }
                Ok(())
            });
            let s = val(int(&a, "SELECT sum(n) FROM k"));
            format!("{e} wrong={} sum={s} {}", get(&wrong), text(&a, CHECK))
        }
        // rows come in order: a count that is not the largest number, or that
        // is less than before, is a snapshot that never was
        "threads_checkpoints_and_readers" => {
            let a = create_wal(db)?;
            let wrong = counter();
            let (w, file) = (wrong.clone(), db.to_string());
            let e = all(4, move |i| {
                let c = side(&file, i)?;
                let mut last = 0;
                match i {
                    0 => {
                        for _ in 0..1500 {
                            insist(|| c.execute("INSERT INTO t(x) VALUES(zeroblob(900))", []))?;
                        }
                    }
                    1 => {
                        for j in 0..200 {
                            let mode = match j % 4 {
                                0 => CheckpointMode::PASSIVE,
                                1 => CheckpointMode::FULL,
                                2 => CheckpointMode::RESTART,
                                _ => CheckpointMode::TRUNCATE,
                            };
                            c.busy_timeout(ms(20))?;
                            match c.wal_checkpoint_v2(Some("x"), mode) {
                                Err(e) if !is_busy(&e) => return Err(e),
                                _ => {}
                            }
                        }
                    }
                    _ => {
                        for _ in 0..1000 {
                            let (n, top) = insist(|| {
                                c.query_row("SELECT count(*), max(id) FROM t", [], |r| {
                                    Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
                                })
                            })?;
                            if n != top || n < last {
                                add(&w);
                            }
                            last = n;
                        }
                    }
                }
                Ok(())
            });
            format!(
                "{e} wrong={} rows={} {}",
                get(&wrong),
                count(&a),
                text(&a, CHECK)
            )
        }
        "threads_snapshot_stays" => {
            let a = create_wal(db)?;
            let wrong = counter();
            let (w, file) = (wrong.clone(), db.to_string());
            let e = all(4, move |i| {
                let c = side(&file, i)?;
                for _ in 0..150 {
                    if i < 2 {
                        for _ in 0..4 {
                            insist(|| c.execute("INSERT INTO t(x) VALUES('n')", []))?;
                        }
                        continue;
                    }
                    c.execute_batch("BEGIN")?;
                    let sql = "SELECT count(*) FROM t";
                    let first = insist(|| int(&c, sql))?;
                    for _ in 0..10 {
                        thread::yield_now();
                        if int(&c, sql)? != first {
                            add(&w);
                        }
                    }
                    c.execute_batch("COMMIT")?;
                }
                Ok(())
            });
            format!(
                "{e} wrong={} rows={} {}",
                get(&wrong),
                count(&a),
                text(&a, CHECK)
            )
        }
        // The last connection to close removes the log; the next makes one.
        "threads_open_write_close_wal" | "threads_open_write_close_journal" => {
            drop(if name.ends_with("wal") {
                create_wal(db)?
            } else {
                create(db)?
            });
            let wrong = counter();
            let (w, file) = (wrong.clone(), db.to_string());
            let e = all(4, move |i| {
                for j in 0..60 {
                    let c = side(&file, i + j)?;
                    insist(|| c.execute("INSERT INTO t(x) VALUES(?1)", [i * 1000 + j]))?;
                    let own = insist(|| {
                        c.query_row(
                            "SELECT count(*) FROM t WHERE x>=?1 AND x<=?2 AND typeof(x)='integer'",
                            [i * 1000, i * 1000 + j],
                            |r| r.get::<_, i64>(0),
                        )
                    })?;
                    if own != j + 1 {
                        add(&w);
                    }
                }
                Ok(())
            });
            let a = open(db)?;
            format!(
                "{e} wrong={} rows={} {}",
                get(&wrong),
                count(&a),
                text(&a, CHECK)
            )
        }
        // Transactions over two files, which each side has the other way
        // round. Who is refused gives its locks back and tries again.
        "threads_two_files_wal" | "threads_two_files_journal" => {
            let two = format!("{db}.two");
            for f in [db, two.as_str()] {
                let c = if name.ends_with("wal") {
                    create_wal(f)?
                } else {
                    create(f)?
                };
                c.execute_batch("CREATE TABLE k(n); INSERT INTO k VALUES(500)")?;
            }
            let (one, other) = (db.to_string(), two.clone());
            let e = all(2, move |i| {
                let (mine, theirs) = if i == 0 {
                    (&one, &other)
                } else {
                    (&other, &one)
                };
                let c = open(mine)?;
                c.busy_timeout(ms(5))?;
                insist(|| attach(&c, theirs, "o"))?;
                insist(|| c.execute_batch("PRAGMA synchronous=OFF; PRAGMA o.synchronous=OFF"))?;
                for _ in 0..150 {
                    insist(|| {
                        let r = c.execute_batch(
                            "BEGIN IMMEDIATE; UPDATE main.k SET n=n-1; UPDATE o.k SET n=n+1; COMMIT",
                        );
                        if r.is_err() && !c.is_autocommit() {
                            c.execute_batch("ROLLBACK")?;
                        }
                        if r.is_err() {
                            thread::sleep(ms(2 * i as u64));
                        }
                        r
                    })?;
                }
                Ok(())
            });
            let (a, b) = (open(db)?, open(&two)?);
            let sql = "SELECT n FROM k";
            format!("{e} {} {}", val(int(&a, sql)), val(int(&b, sql)))
        }
        // One writer that never waits, readers of the other instance and no
        // checkpoints: a reader keeps the writer out only when it finds the
        // index half written, which is rare. The number itself goes to
        // stderr (part.sh prints it into the log).
        "threads_readers_do_not_refuse_the_writer" => {
            let a = create_wal(db)?;
            a.execute_batch("PRAGMA wal_autocheckpoint=0")?;
            let refused = counter();
            let (r, file) = (refused.clone(), db.to_string());
            let e = all(4, move |i| {
                let c = side(&file, if i == 0 { 0 } else { 1 })?;
                c.busy_timeout(ms(if i == 0 { 0 } else { PATIENT }))?;
                c.execute_batch("PRAGMA wal_autocheckpoint=0")?;
                for _ in 0..10_000 {
                    if i == 0 {
                        match c.execute("UPDATE t SET x='n' WHERE id=1", []) {
                            Err(e) if is_busy(&e) => {
                                add(&r);
                            }
                            Err(e) => return Err(e),
                            Ok(_) => {}
                        }
                    } else {
                        int(&c, "SELECT count(*) FROM t")?;
                    }
                }
                Ok(())
            });
            eprintln!("note: {} of 10000 writes were refused", get(&refused));
            format!("{e} over_2_percent={}", get(&refused) > 200)
        }
        _ => return Ok(None),
    };
    Ok(Some(line))
}
