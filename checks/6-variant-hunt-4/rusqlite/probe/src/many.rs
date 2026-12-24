//! Several threads (totals only), and times (`us=N`, judged by part.sh).
use crate::util::*;
use rusqlite::{Connection, Result, TransactionBehavior};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

const THREADS: i64 = 8;
const EACH: i64 = 30;

fn connect(path: &str) -> Result<Connection> {
    let c = open(path)?;
    c.busy_timeout(ms(30_000))?;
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

/// Small autocommit writes while `idle` other connections of the file, each
/// of which has read it once, do nothing.
fn writes_beside_idle(db: &str, idle: usize, wal: bool) -> Result<String> {
    let c = connect(db)?;
    if wal {
        c.execute_batch("PRAGMA journal_mode=WAL")?;
    }
    c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x)")?;
    let mut others = Vec::new();
    for _ in 0..idle {
        let o = connect(db)?;
        int(&o, "SELECT count(*) FROM t")?;
        others.push(o);
    }
    let mut s = c.prepare("INSERT INTO t(x) VALUES(?1)")?;
    let r = best(|| {
        for i in 0..500 {
            s.execute([i])?;
        }
        Ok(())
    })?;
    drop(others);
    Ok(r)
}

pub fn case(name: &str, db: &str) -> Result<Option<String>> {
    let path = db.to_string();
    let n = THREADS * EACH;
    Ok(Some(match name {
        // Four threads move one unit in a transaction, four read the sum,
        // without WAL: each side waits for the other.
        "threads_readers_and_writers" => {
            let c = connect(db)?;
            c.execute_batch(
                "CREATE TABLE k(id INTEGER PRIMARY KEY, n); INSERT INTO k VALUES(1,500),(2,500)",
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
                "{e} reads={} always_1000={} moved={}",
                sums.len(),
                sums.iter().all(|s| *s == 1000),
                int(&c, "SELECT n FROM k WHERE id=2")? - 500
            )
        }
        // Eight connections that any of eight threads may use next.
        "threads_connections_change_threads" => {
            let c = connect(db)?;
            c.execute_batch("CREATE TABLE k(t, x)")?;
            let mut pool = Vec::new();
            for _ in 0..THREADS {
                pool.push(connect(db)?);
            }
            let pool = Arc::new(Mutex::new(pool));
            let (ids, e) = threads(move |i| {
                let mut ids = Vec::new();
                for j in 0..EACH {
                    let c = pool.lock().unwrap().pop().expect("a connection");
                    let sql = "INSERT INTO k VALUES(?1,?2) RETURNING rowid";
                    let r = c.query_row(sql, [i, j], |r| r.get(0));
                    pool.lock().unwrap().insert(0, c);
                    ids.push(r?);
                }
                Ok(ids)
            });
            format!(
                "{e} each_once={} rows={}",
                ids == (1..=n).collect::<Vec<i64>>(),
                int(&c, "SELECT count(DISTINCT t*1000+x) FROM k")?
            )
        }
        // One connection is interrupted again and again; another connection of
        // the same file must never see it.
        "threads_interrupt_reaches_one_connection" => {
            let b = create(db)?;
            b.execute_batch("PRAGMA synchronous=OFF")?;
            b.busy_timeout(ms(30_000))?;
            let a = connect(db)?;
            let h = a.get_interrupt_handle();
            let done = Arc::new(AtomicBool::new(false));
            let (done1, done2) = (done.clone(), done.clone());
            let ta = thread::spawn(move || {
                let mut other_errors = 0;
                while !done1.load(SeqCst) {
                    let r = int(
                        &a,
                        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<5000)
                         SELECT sum(i) FROM n",
                    );
                    if r.is_err_and(|e| !err(&e).contains("OperationInterrupted")) {
                        other_errors += 1;
                    }
                }
                other_errors
            });
            let ti = thread::spawn(move || {
                while !done2.load(SeqCst) {
                    h.interrupt();
                    thread::sleep(ms(1));
                }
            });
            let mut errors = Vec::new();
            for _ in 0..200 {
                if let Err(e) = b.execute("INSERT INTO t(x) VALUES('n')", []) {
                    errors.push(err(&e));
                }
                if let Err(e) = int(&b, "SELECT count(*) FROM t") {
                    errors.push(err(&e));
                }
            }
            done.store(true, SeqCst);
            joined(ti);
            let other = joined(ta);
            errors.dedup();
            format!(
                "errors={errors:?} other_errors_of_the_interrupted={other} rows={}",
                count(&b)
            )
        }
        // RETURNING through batches, beside readers, from every thread.
        "threads_batch_returning_beside_readers" => {
            let c = connect(db)?;
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x)")?;
            let (reads, e) = threads(move |i| {
                let c = connect(&path)?;
                let mut reads = Vec::new();
                for _ in 0..EACH {
                    if i % 2 == 0 {
                        c.execute_batch("INSERT INTO t(x) VALUES('n') RETURNING id")?;
                    } else {
                        c.execute_batch("BEGIN")?;
                        let a = int(&c, "SELECT count(*) FROM t")?;
                        thread::sleep(ms(1));
                        let b = int(&c, "SELECT count(*) FROM t")?;
                        c.execute_batch("COMMIT")?;
                        reads.push(b - a);
                    }
                }
                Ok(reads)
            });
            format!(
                "{e} snapshots_kept={} rows={}",
                reads.iter().all(|r| *r == 0),
                count(&c)
            )
        }
        // ---- times
        "time_writes_no_idle_connection" => writes_beside_idle(db, 0, false)?,
        "time_writes_100_idle_connections" => writes_beside_idle(db, 100, false)?,
        "time_writes_400_idle_connections" => writes_beside_idle(db, 400, false)?,
        "time_wal_writes_100_idle_connections" => writes_beside_idle(db, 100, true)?,
        "time_long_batch" | "time_long_batch_10000" | "time_long_batch_50000" => {
            let n = match name {
                "time_long_batch_10000" => 10000,
                "time_long_batch_50000" => 50000,
                _ => 20000,
            };
            let c = connect(db)?;
            c.execute_batch("CREATE TABLE t(x)")?;
            let sql = format!("BEGIN;{}COMMIT", "INSERT INTO t VALUES(1);".repeat(n));
            best(|| c.execute_batch(&sql))?
        }
        "time_prepare_with_collation_needed_and_authorizer" => {
            let mut c = connect(db)?;
            c.execute_batch("CREATE TABLE t(a,b,c,d,e,f)")?;
            c.collation_needed(|_, _| Ok(()))?;
            authorized(&mut c, false)?;
            let sql = "SELECT a,b,c,d,e,f FROM t WHERE a=1 AND b=2 AND c=3 ORDER BY d,e,f";
            best(|| {
                for _ in 0..3000 {
                    c.prepare(sql)?;
                }
                Ok(())
            })?
        }
        "time_wal_two_writers_in_turns" => {
            let a = connect(db)?;
            a.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(x)")?;
            let b = connect(db)?;
            let mut s1 = a.prepare("INSERT INTO t VALUES(?1)")?;
            let mut s2 = b.prepare("INSERT INTO t VALUES(?1)")?;
            best(|| {
                for i in 0..1500 {
                    s1.execute([i])?;
                    s2.execute([i])?;
                }
                Ok(())
            })?
        }
        _ => return Ok(None),
    }))
}
