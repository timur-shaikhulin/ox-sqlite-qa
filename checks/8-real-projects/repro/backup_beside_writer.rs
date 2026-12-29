//! Does a backup end while another connection writes every 5 ms? In steps of 100 pages, as
//! `Connection::backup` makes them, and in one step of all pages. Times go to $QA_TIMES.
use rusqlite::{backup::{Backup, StepResult}, Connection, Result};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(8);

fn main() -> Result<()> {
    let mut times = std::fs::OpenOptions::new().append(true).create(true).open(std::env::var("QA_TIMES").unwrap()).unwrap();
    let exe = std::env::current_exe().unwrap();
    let engine = if exe.to_string_lossy().contains("target-orig") { "original" } else { "ox-sqlite" };
    for mode in ["wal", "delete"] {
        for rows in [4000, 16000, 64000] {
            let path = format!("{mode}-{rows}.db");
            let open = || -> Result<Connection> {
                let c = Connection::open(&path)?;
                c.busy_timeout(Duration::from_secs(20))?;
                c.execute_batch("PRAGMA synchronous=OFF")?;
                Ok(c)
            };
            let (w, from) = (open()?, open()?);
            w.query_row(&format!("PRAGMA journal_mode={mode}"), [], |_| Ok(()))?;
            w.execute_batch(&format!(
                "CREATE TABLE t(a INTEGER PRIMARY KEY, n, b);
                 WITH RECURSIVE i(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM i WHERE i < {rows}) INSERT INTO t SELECT i, 0, zeroblob(3900) FROM i"
            ))?;
            let (stop, writes) = (AtomicBool::new(false), AtomicU64::new(0));
            std::thread::scope(|s| {
                let (stopped, count) = (&stop, &writes);
                s.spawn(move || {
                    while !stopped.load(Relaxed) {
                        w.execute_batch(&format!("UPDATE t SET n = n + 1 WHERE a IN (1, {rows})")).unwrap();
                        count.fetch_add(1, Relaxed);
                        std::thread::sleep(Duration::from_millis(5));
                    }
                });
                for pages in [100, -1] {
                    let r = (|| -> Result<(bool, u64, Duration, bool)> {
                        let mut to = Connection::open_in_memory()?;
                        let (t, mut steps, mut ended) = (Instant::now(), 0, false);
                        {
                            let b = Backup::new(&from, &mut to)?;
                            while !ended && t.elapsed() < LIMIT {
                                ended = b.step(pages)? == StepResult::Done;
                                steps += 1;
                            }
                        }
                        let took = t.elapsed();
                        let same = !ended || to.query_row(
                            &format!("SELECT (SELECT n FROM t WHERE a = 1) = (SELECT n FROM t WHERE a = {rows})"), [], |r| r.get(0))?;
                        Ok((ended, steps, took, same))
                    })();
                    match r {
                        Ok((ended, steps, took, same)) => {
                            println!("{mode} {rows} pages, steps of {pages}: {}, one state: {same}", if ended { "ends" } else { "does not end in 8 s" });
                            writeln!(times, "{engine}\t{mode}\t{rows}\t{pages}\tended={ended}\t{steps} steps\t{} ms\t{} writes so far", took.as_millis(), writes.load(Relaxed)).unwrap();
                        }
                        Err(e) => println!("{mode} {rows} pages, steps of {pages}: {e}"),
                    }
                }
                stop.store(true, Relaxed);
            });
        }
    }
    Ok(())
}
