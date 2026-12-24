//! What a fuzzer of the Rust API and a scan of speed have found, one case per
//! run: `speed-probe CASE DIR` prints one line, for a `time_` case the least
//! milliseconds of three runs of what is timed.
//! Exit 3: a step that is not the one under test failed.
use rusqlite::{backup::Backup, Connection, Result};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match run(&args[1], &args[2]) {
        Ok(s) => println!("{}", s.replace(['\t', '\n'], " ")),
        Err(e) => {
            println!("setup {e}");
            std::process::exit(3);
        }
    }
}

/// The least milliseconds of three runs; what a run gives must be `want`.
fn least(want: i64, mut f: impl FnMut() -> Result<i64>) -> Result<String> {
    let mut best = u128::MAX;
    for _ in 0..3 {
        let start = Instant::now();
        let got = std::hint::black_box(f()?);
        best = best.min(start.elapsed().as_millis());
        if got != want {
            return Ok(format!("exit=1 {got} instead of {want}"));
        }
    }
    Ok(best.to_string())
}

/// A table `t` of `n` small rows, in memory.
fn small_rows(n: i64) -> Result<Connection> {
    let c = Connection::open_in_memory()?;
    c.execute_batch(&format!(
        "CREATE TABLE t(id INTEGER PRIMARY KEY, i INTEGER, s TEXT, r REAL);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<{n})
         INSERT INTO t SELECT i, i, 'word'||(1000000+i), i*1.5 FROM n"
    ))?;
    Ok(c)
}

/// About `mb` MB of rows of 1000 bytes in `c`.
fn big_rows(c: &Connection, mb: i64) -> Result<()> {
    c.execute_batch(&format!(
        "PRAGMA synchronous=OFF; CREATE TABLE t(b BLOB);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<{})
         INSERT INTO t SELECT randomblob(1000) FROM n",
        mb * 1000
    ))
}

fn count(c: &Connection) -> Result<i64> {
    c.query_row("SELECT count(*) FROM t", [], |r| r.get(0))
}

/// The whole database of `from` into the new database `to`, in one step.
fn copy(from: &Connection, mut to: Connection) -> Result<i64> {
    to.execute_batch("PRAGMA synchronous=OFF")?;
    Backup::new(from, &mut to)?.step(-1)?;
    count(&to)
}

/// `changes()` and `total_changes()` of `b` before and after `sql`, which
/// fails before it runs, because of what `other` does in another connection.
fn counts(b: &Connection, sql: &str, other: impl FnOnce() -> Result<()>) -> Result<String> {
    b.execute("INSERT INTO kept VALUES (1),(2),(3),(4),(5)", [])?;
    b.execute("INSERT INTO kept VALUES (6),(7),(8)", [])?;
    let before = (b.changes(), b.total_changes());
    other()?;
    let e = match b.execute(sql, []) {
        Ok(_) => return Ok("setup: it did not fail".into()),
        Err(e) => e,
    };
    Ok(format!("{before:?} then {:?} ({e})", (b.changes(), b.total_changes())))
}

fn run(case: &str, dir: &str) -> Result<String> {
    let file = |name: &str| format!("{dir}/{name}");
    let two = || -> Result<(Connection, Connection)> {
        let a = Connection::open(file("a.db"))?;
        a.execute_batch("CREATE TABLE kept(x); CREATE TABLE gone(x)")?;
        Ok((a, Connection::open(file("a.db"))?))
    };
    const INSERT: &str = "INSERT INTO gone VALUES (1)";
    Ok(match case {
        "control_version" => Connection::open_in_memory()?.query_row("SELECT sqlite_version()", [], |r| r.get(0))?,
        "counts_after_dropped_table" => {
            let (a, b) = two()?;
            counts(&b, INSERT, || a.execute_batch("DROP TABLE gone"))?
        }
        "counts_after_dropped_table_beside_reader" => {
            let (a, b) = two()?;
            let r = Connection::open(file("a.db"))?;
            counts(&b, INSERT, || {
                a.execute_batch("DROP TABLE gone")?;
                r.execute_batch("BEGIN; SELECT * FROM kept")
            })?
        }
        "counts_after_dropped_column_beside_reader" => {
            let (a, b) = two()?;
            a.execute_batch("ALTER TABLE gone ADD COLUMN y")?;
            let r = Connection::open(file("a.db"))?;
            counts(&b, "INSERT INTO gone(y) VALUES (1)", || {
                a.execute_batch("ALTER TABLE gone DROP COLUMN y")?;
                r.execute_batch("BEGIN; SELECT * FROM kept")
            })?
        }
        "counts_after_locked_by_writer" => {
            let (a, b) = two()?;
            b.busy_timeout(std::time::Duration::from_millis(20))?;
            counts(&b, INSERT, || a.execute_batch("BEGIN IMMEDIATE"))?
        }
        "counts_after_locked_by_writer_and_busy_handler" => {
            let (a, mut b) = two()?;
            b.busy_handler(Some(|n| n < 10))?;
            counts(&b, INSERT, || a.execute_batch("BEGIN IMMEDIATE"))?
        }
        "counts_after_locked_by_reader" => {
            let (a, b) = two()?;
            b.busy_timeout(std::time::Duration::from_millis(20))?;
            counts(&b, INSERT, || a.execute_batch("BEGIN; SELECT * FROM kept"))?
        }
        "counts_after_dropped_table_with_busy_handler" => {
            let (a, mut b) = two()?;
            b.busy_handler(Some(|n| n < 10))?;
            counts(&b, INSERT, || a.execute_batch("DROP TABLE gone"))?
        }
        "counts_after_dropped_table_attached" => {
            let (a, _) = two()?;
            let b = Connection::open(file("b.db"))?;
            b.execute("ATTACH ?1 AS a", [file("a.db")])?;
            counts(&b, INSERT, || a.execute_batch("DROP TABLE gone"))?
        }
        "time_rows_integer" => {
            const N: i64 = 2_500_000;
            let c = small_rows(N)?;
            least(N * (N + 1) / 2, || {
                let mut s = c.prepare("SELECT i FROM t")?;
                let mut rows = s.query([])?;
                let mut sum = 0;
                while let Some(r) = rows.next()? {
                    sum += r.get::<_, i64>(0)?;
                }
                Ok(sum)
            })?
        }
        "time_rows_text" => {
            const N: i64 = 1_500_000;
            let c = small_rows(N)?;
            least(N * 11, || {
                let mut s = c.prepare("SELECT s FROM t")?;
                let rows = s.query_map([], |r| r.get::<_, String>(0))?;
                rows.map(|s| Ok(s?.len() as i64)).sum()
            })?
        }
        "time_rows_four_columns" => {
            const N: i64 = 1_000_000;
            let c = small_rows(N)?;
            least(N * (N + 1) / 2 + N * 11, || {
                let mut s = c.prepare("SELECT id, i, s, r FROM t")?;
                let rows = s.query_map([], |r| {
                    let (_, i, s, _): (i64, i64, String, f64) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
                    Ok(i + s.len() as i64)
                })?;
                rows.sum()
            })?
        }
        // (the same table read inside the engine: its own price)
        "time_rows_inside" => {
            const N: i64 = 2_500_000;
            let c = small_rows(N)?;
            least(N * (N + 1) / 2, || c.query_row("SELECT sum(i) FROM t", [], |r| r.get(0)))?
        }
        "time_localtime" => {
            let c = small_rows(700_000)?;
            least(700_000, || {
                c.query_row("SELECT count(datetime(i*1000,'unixepoch','localtime')) FROM t", [], |r| r.get(0))
            })?
        }
        "time_backup_memory_to_memory" => {
            let c = Connection::open_in_memory()?;
            big_rows(&c, 200)?;
            least(200_000, || copy(&c, Connection::open_in_memory()?))?
        }
        "time_backup_file_to_memory" => {
            let c = Connection::open(file("a.db"))?;
            big_rows(&c, 150)?;
            least(150_000, || copy(&c, Connection::open_in_memory()?))?
        }
        "time_backup_file_to_file" => {
            let c = Connection::open(file("a.db"))?;
            big_rows(&c, 150)?;
            least(150_000, || {
                let _ = std::fs::remove_file(file("b.db"));
                copy(&c, Connection::open(file("b.db"))?)
            })?
        }
        _ => "setup: no such case".into(),
    })
}
