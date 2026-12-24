//! How long the work with two instances takes: us=N, the best of three runs.
use crate::util::*;
use rusqlite::wal::CheckpointMode;
use rusqlite::{Connection, Result};
use std::time::Instant;

const INSERT: &str = "INSERT INTO t(x) VALUES('n')";
const COUNT: &str = "SELECT count(*) FROM t WHERE id<10";

fn pair(db: &str, run: i32, wal: bool) -> Result<(Connection, Connection)> {
    let f = format!("{db}.{run}");
    let a = if wal { create_wal(&f)? } else { create(&f)? };
    a.execute_batch("PRAGMA synchronous=OFF")?;
    let m = attached(&f)?;
    m.execute_batch("PRAGMA x.synchronous=OFF")?;
    int(&m, COUNT)?;
    Ok((a, m))
}

pub fn case(name: &str, db: &str) -> Result<Option<String>> {
    let mut best = u128::MAX;
    for run in 0..3 {
        let (a, m) = pair(db, run, name != "time_alternate_journal")?;
        let start;
        match name {
            // a commit in one instance, then in the other
            "time_alternate_wal" => {
                start = Instant::now();
                for _ in 0..3000 {
                    a.prepare_cached(INSERT)?.execute([])?;
                    m.prepare_cached(INSERT)?.execute([])?;
                }
            }
            "time_alternate_journal" => {
                start = Instant::now();
                for _ in 0..500 {
                    a.prepare_cached(INSERT)?.execute([])?;
                    m.prepare_cached(INSERT)?.execute([])?;
                }
            }
            "time_write_read_other" => {
                start = Instant::now();
                for _ in 0..3000 {
                    a.prepare_cached(INSERT)?.execute([])?;
                    m.prepare_cached(COUNT)?
                        .query_row([], |r| r.get::<_, i64>(0))?;
                }
            }
            "time_reads_no_writer" => {
                add_row(&a);
                start = Instant::now();
                for _ in 0..30_000 {
                    m.prepare_cached(COUNT)?
                        .query_row([], |r| r.get::<_, i64>(0))?;
                }
            }
            // small commits while the log is long (30000 frames)
            "time_small_commits_long_log" => {
                for c in [&a, &m] {
                    c.execute_batch("PRAGMA wal_autocheckpoint=0")?;
                }
                many_rows(&a, 30_000, 3900)?;
                int(&m, COUNT)?;
                start = Instant::now();
                for _ in 0..1000 {
                    a.prepare_cached(INSERT)?.execute([])?;
                    m.prepare_cached(INSERT)?.execute([])?;
                }
            }
            // the log starts again each time: nothing of the index is kept
            "time_checkpoint_loop" => {
                start = Instant::now();
                for i in 0..600 {
                    let (w, c, s) = if i % 2 == 0 {
                        (&m, &a, "main")
                    } else {
                        (&a, &m, "x")
                    };
                    for _ in 0..5 {
                        w.prepare_cached(INSERT)?.execute([])?;
                    }
                    c.wal_checkpoint_v2(Some(s), CheckpointMode::TRUNCATE)?;
                }
            }
            "time_large_transactions" => {
                m.execute_batch("PRAGMA x.cache_size=100")?;
                start = Instant::now();
                for _ in 0..5 {
                    many_rows(&m, 5000, 3900)?;
                    int(&a, "SELECT count(*) FROM t")?;
                }
            }
            _ => return Ok(None),
        }
        best = best.min(start.elapsed().as_micros());
        drop(a);
        drop(m);
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{db}.{run}{end}"));
        }
    }
    Ok(Some(format!("us={best}")))
}
