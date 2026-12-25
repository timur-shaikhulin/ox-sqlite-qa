use crate::util::*;
use rusqlite::functions::{Aggregate, Context, FunctionFlags, WindowAggregate};
use rusqlite::Result;
use std::path::Path;
use std::time::Instant;

const UTF8: FunctionFlags = FunctionFlags::SQLITE_UTF8;

struct WinSum;

impl Aggregate<i64, i64> for WinSum {
    fn init(&self, _: &mut Context<'_>) -> Result<i64> {
        Ok(0)
    }
    fn step(&self, ctx: &mut Context<'_>, acc: &mut i64) -> Result<()> {
        *acc += ctx.get::<i64>(0)?;
        Ok(())
    }
    fn finalize(&self, _: &mut Context<'_>, acc: Option<i64>) -> Result<i64> {
        Ok(acc.unwrap_or(0))
    }
}

impl WindowAggregate<i64, i64> for WinSum {
    fn value(&self, acc: Option<&mut i64>) -> Result<i64> {
        Ok(acc.map_or(0, |a| *a))
    }
    fn inverse(&self, ctx: &mut Context<'_>, acc: &mut i64) -> Result<()> {
        *acc -= ctx.get::<i64>(0)?;
        Ok(())
    }
}

pub fn run(case: &str, _: &Path) -> Result<Option<String>> {
    let c = memory()?;
    let ms = match case {
        "time_scalar_fn" => {
            c.create_scalar_function("add1", 1, UTF8 | FunctionFlags::SQLITE_DETERMINISTIC, |ctx| {
                Ok(ctx.get::<i64>(0)? + 1)
            })?;
            c.execute_batch(
                "CREATE TABLE nums(x INTEGER);
                 WITH RECURSIVE cnt(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM cnt WHERE n < 1200000)
                 INSERT INTO nums SELECT n FROM cnt;",
            )?;
            let mut s = c.prepare("SELECT sum(add1(x)) FROM nums")?;
            let t0 = Instant::now();
            let sum: i64 = s.query_row([], |r| r.get(0))?;
            let elapsed = t0.elapsed().as_millis();
            std::hint::black_box(sum);
            elapsed
        }
        "time_window_sliding" => {
            c.create_window_function("wsum", 1, UTF8, WinSum)?;
            c.execute_batch(
                "CREATE TABLE nums(id INTEGER PRIMARY KEY, x INTEGER);
                 WITH RECURSIVE cnt(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM cnt WHERE n < 150000)
                 INSERT INTO nums SELECT n, n % 97 FROM cnt;",
            )?;
            let mut s = c.prepare(
                "SELECT sum(v) FROM (SELECT wsum(x) OVER (ORDER BY id ROWS BETWEEN 10 PRECEDING AND 10 FOLLOWING) AS v FROM nums)",
            )?;
            let t0 = Instant::now();
            let sum: i64 = s.query_row([], |r| r.get(0))?;
            let elapsed = t0.elapsed().as_millis();
            std::hint::black_box(sum);
            elapsed
        }
        "time_collation_sort" => {
            c.create_collation("rust_rev", |a, b| b.cmp(a))?;
            c.execute_batch(
                "CREATE TABLE words(s TEXT);
                 WITH RECURSIVE cnt(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM cnt WHERE n < 150000)
                 INSERT INTO words SELECT printf('w%06d', (n * 7919) % 150000) FROM cnt;",
            )?;
            let mut s = c.prepare("SELECT count(*) FROM (SELECT s FROM words ORDER BY s COLLATE rust_rev)")?;
            let t0 = Instant::now();
            let cnt: i64 = s.query_row([], |r| r.get(0))?;
            let elapsed = t0.elapsed().as_millis();
            std::hint::black_box(cnt);
            elapsed
        }
        "time_prepare_cached" => {
            c.execute_batch(
                "CREATE TABLE kv(k INTEGER PRIMARY KEY, v INTEGER);
                 WITH RECURSIVE cnt(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM cnt WHERE n < 99)
                 INSERT INTO kv SELECT n, n * 10 FROM cnt;",
            )?;
            let t0 = Instant::now();
            let mut acc = 0i64;
            for i in 0..200_000i64 {
                let mut s = c.prepare_cached("SELECT v FROM kv WHERE k = ?1")?;
                acc += s.query_row([i % 100], |r| r.get::<_, i64>(0))?;
            }
            let elapsed = t0.elapsed().as_millis();
            std::hint::black_box(acc);
            elapsed
        }
        _ => return Ok(None),
    };
    Ok(Some(ms.to_string()))
}
