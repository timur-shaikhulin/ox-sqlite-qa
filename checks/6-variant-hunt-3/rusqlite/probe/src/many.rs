//! Several threads (totals only), and times (`us=N`, judged by part.sh).
use crate::util::*;
use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, Result, TransactionBehavior};
use std::thread;
use std::time::Instant;

const THREADS: i64 = 4;
const EACH: i64 = 40;

fn connect(path: &str) -> Result<Connection> {
    let c = open(path)?;
    c.busy_timeout(ms(20_000))?;
    c.execute_batch("PRAGMA synchronous=OFF")?;
    Ok(c)
}

/// Runs `f(thread number)` in THREADS threads; the errors, if any.
fn threads(
    f: impl Fn(i64) -> Result<Vec<i64>> + Send + Sync + Clone + 'static,
) -> (Vec<i64>, String) {
    let hs: Vec<_> = (0..THREADS)
        .map(|i| {
            let f = f.clone();
            thread::spawn(move || f(i))
        })
        .collect();
    let (mut all, mut errors) = (Vec::new(), Vec::new());
    for h in hs {
        match joined(h) {
            Ok(v) => all.extend(v),
            Err(e) => errors.push(err(&e)),
        }
    }
    all.sort_unstable();
    errors.sort_unstable();
    (all, format!("errors={errors:?}"))
}

/// The best time of three runs of `f`, in microseconds.
fn best(mut f: impl FnMut() -> Result<()>) -> Result<String> {
    let mut us = u128::MAX;
    for _ in 0..3 {
        let t = Instant::now();
        f()?;
        us = us.min(t.elapsed().as_micros());
    }
    Ok(format!("us={us}"))
}

pub fn case(name: &str, db: &str) -> Result<Option<String>> {
    let path = db.to_string();
    let other = format!("{db}2");
    let n = THREADS * EACH;
    Ok(Some(match name {
        "threads_immediate_counter" => {
            let c = connect(db)?;
            c.execute_batch("CREATE TABLE k(n); INSERT INTO k VALUES(0)")?;
            let (_, e) = threads(move |_| {
                let mut c = connect(&path)?;
                for _ in 0..EACH {
                    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
                    let v = int(&tx, "SELECT n FROM k")?;
                    tx.execute("UPDATE k SET n=?1", [v + 1])?;
                    tx.commit()?;
                }
                Ok(Vec::new())
            });
            format!("{e} total={}", int(&c, "SELECT n FROM k")? == n)
        }
        "threads_update_returning" => {
            let c = connect(db)?;
            c.execute_batch("CREATE TABLE k(n); INSERT INTO k VALUES(0)")?;
            let (all, e) = threads(move |_| {
                let c = connect(&path)?;
                let mut s = c.prepare("UPDATE k SET n=n+1 RETURNING n")?;
                let mut got = Vec::new();
                for _ in 0..EACH {
                    got.push(s.query_row([], |r| r.get(0))?);
                }
                Ok(got)
            });
            let each_once = all == (1..=n).collect::<Vec<i64>>();
            format!("{e} each_once={each_once}")
        }
        "threads_wal_sum_is_constant" => {
            let c = connect(db)?;
            c.execute_batch(
                "PRAGMA journal_mode=WAL; CREATE TABLE k(id INTEGER PRIMARY KEY, n);
                 INSERT INTO k VALUES(1,50),(2,50)",
            )?;
            let (sums, e) = threads(move |i| {
                let mut c = connect(&path)?;
                let mut sums = Vec::new();
                for _ in 0..EACH {
                    if i % 2 == 0 {
                        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
                        tx.execute("UPDATE k SET n=n-1 WHERE id=1", [])?;
                        tx.execute("UPDATE k SET n=n+1 WHERE id=2", [])?;
                        tx.commit()?;
                    } else {
                        sums.push(int(&c, "SELECT sum(n) FROM k")?);
                    }
                }
                Ok(sums)
            });
            format!(
                "{e} reads={} always_100={} moved={}",
                sums.len(),
                sums.iter().all(|s| *s == 100),
                val(int(&c, "SELECT n FROM k WHERE id=2"))
            )
        }
        "threads_open_write_close" => {
            create(db)?;
            let (_, e) = threads(move |i| {
                for j in 0..EACH {
                    let c = connect(&path)?;
                    c.execute("INSERT INTO t VALUES(?1,'n')", [1000 * (i + 1) + j])?;
                    c.close().map_err(|(_, e)| e)?;
                }
                Ok(Vec::new())
            });
            let c = open(db)?;
            format!(
                "{e} rows={} {}",
                count(&c),
                val(c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)))
            )
        }
        "threads_blob_writes" => {
            create(db)?;
            let (_, e) = threads(move |i| {
                let c = connect(&path)?;
                c.execute("INSERT INTO t VALUES(?1, zeroblob(40))", [10 + i])?;
                for j in 0..EACH {
                    let mut b = c.blob_open("main", "t", "x", 10 + i, false)?;
                    b.write_at(&[1], j as usize)?;
                    b.close()?;
                }
                Ok(Vec::new())
            });
            let sql = "SELECT count(*) FROM t WHERE id>=10 AND instr(x, x'00')=0 AND length(x)=40";
            format!("{e} complete={}", val(int(&open(db)?, sql)))
        }
        "threads_backup_while_writing" => {
            let c = connect(db)?;
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x)")?;
            c.execute("INSERT INTO t VALUES(1, zeroblob(200000))", [])?;
            let h = thread::spawn(move || -> Result<()> {
                for _ in 0..EACH {
                    c.execute("INSERT INTO t(x) VALUES('n')", [])?;
                    thread::sleep(ms(1));
                }
                Ok(())
            });
            let from = connect(db)?;
            let mut to = connect(&other)?;
            let r = {
                let b = Backup::new(&from, &mut to)?;
                val(b.run_to_completion(3, ms(1), None))
            };
            let w = val(joined(h));
            let check = val(to.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)));
            format!("{r} writer={w} {check} source={}", count(&from))
        }
        "threads_shared_memory" => {
            let uri = "file:m7?mode=memory&cache=shared";
            let c = Connection::open(uri)?;
            c.execute_batch("CREATE TABLE k(n); INSERT INTO k VALUES(0)")?;
            let (_, e) = threads(move |_| {
                let c = Connection::open(uri)?;
                for _ in 0..EACH {
                    // (a locked table is not waited for)
                    loop {
                        match c.execute("UPDATE k SET n=n+1", []) {
                            Ok(_) => break,
                            Err(e) if err(&e).contains("Locked") || err(&e).contains("Busy") => {
                                thread::sleep(ms(1));
                            }
                            Err(e) => return Err(e),
                        }
                    }
                }
                Ok(Vec::new())
            });
            format!("{e} total={}", int(&c, "SELECT n FROM k")? == n)
        }
        // ---- times
        "time_backup_one_page_steps" | "time_backup_100_page_steps" => {
            let from = connect(db)?;
            from.execute_batch("CREATE TABLE t(x)")?;
            for _ in 0..40 {
                from.execute("INSERT INTO t VALUES(zeroblob(400000))", [])?;
            }
            let pages = if name.contains("one") { 1 } else { 100 };
            let mut k = 0;
            best(|| {
                k += 1;
                let mut to = connect(&format!("{other}-{k}"))?;
                let b = Backup::new(&from, &mut to)?;
                while b.step(pages)? != StepResult::Done {}
                Ok(())
            })?
        }
        "time_insert_no_reader" | "time_wal_insert_with_reader" => {
            let c = connect(db)?;
            c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(x)")?;
            let reader = connect(db)?;
            if name.contains("with_reader") {
                reader.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            }
            let mut s = c.prepare("INSERT INTO t VALUES(?1)")?;
            best(|| {
                for i in 0..3000 {
                    s.execute([i])?;
                }
                Ok(())
            })?
        }
        "time_blob_loop_second_connection" => {
            let c = connect(db)?;
            c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(id INTEGER PRIMARY KEY, x)")?;
            c.execute("INSERT INTO t VALUES(1, zeroblob(100))", [])?;
            let _reader = reading(db)?;
            best(|| {
                for i in 0..2000 {
                    let mut b = c.blob_open("main", "t", "x", 1, false)?;
                    b.write_at(&[1], i % 100)?;
                    b.close()?;
                }
                Ok(())
            })?
        }
        "time_returning_loop" => {
            let c = connect(db)?;
            c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(x)")?;
            let _reader = reading(db)?;
            let mut s = c.prepare("INSERT INTO t VALUES(?1) RETURNING rowid")?;
            best(|| {
                for i in 0..3000 {
                    s.query_row([i], |r| r.get::<_, i64>(0))?;
                }
                Ok(())
            })?
        }
        "time_select_with_interrupt_handle" => {
            let c = connect(db)?;
            let _h = c.get_interrupt_handle();
            best(|| {
                int(
                    &c,
                    "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<400000)
                     SELECT sum(i) FROM n",
                )
                .map(|_| ())
            })?
        }
        _ => return Ok(None),
    }))
}
