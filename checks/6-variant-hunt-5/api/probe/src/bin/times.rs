//! What rusqlite does without copying or searching. Each case prints us=N.
#[path = "../util.rs"]
mod util;

use rusqlite::functions::FunctionFlags;
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, Result, MAIN_DB};
use std::path::Path;
use std::rc::Rc;
use util::*;

/// n(i) of 1..=count, and t(b) with one text of `size` bytes.
fn with_text(count: i64, size: i64) -> Result<Connection> {
    let c = memory()?;
    c.execute_batch("CREATE TABLE n(i INTEGER PRIMARY KEY); CREATE TABLE t(b)")?;
    c.execute(
        "WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM c WHERE i < ?1)
         INSERT INTO n SELECT i FROM c",
        [count],
    )?;
    c.execute("INSERT INTO t VALUES(printf('%.*c', ?1, 'x'))", [size])?;
    Ok(c)
}

fn run(case: &str, _: &Path) -> Result<Option<String>> {
    let utf8 = FunctionFlags::SQLITE_UTF8;
    Ok(Some(match case {
        "time_prepare_cached_of_20000" => {
            let c = memory()?;
            c.set_prepared_statement_cache_capacity(20_000);
            let sql: Vec<String> = (0..20_000).map(|i| format!("SELECT {i}")).collect();
            for s in &sql {
                c.prepare_cached(s)?;
            }
            best(|| {
                for s in &sql {
                    c.prepare_cached(s)?;
                }
                Ok(())
            })?
        }
        // the function is given a value of 1 MB that it does not look at
        "time_function_ignores_large_argument" => {
            let c = with_text(3000, 1_000_000)?;
            c.create_scalar_function("f", 1, utf8, |x| Ok(x.len() as i64))?;
            best(|| {
                let n = int(&c, "SELECT sum(f((SELECT b FROM t))) FROM n")?;
                assert_eq!(n, 3000);
                Ok(())
            })?
        }
        // and one that looks at its first byte, through get_raw
        "time_function_reads_first_byte" => {
            let c = with_text(3000, 1_000_000)?;
            c.create_scalar_function("f", 1, utf8, |x| match x.get_raw(0) {
                ValueRef::Text(t) => Ok(i64::from(t[0])),
                _ => Ok(0),
            })?;
            best(|| {
                let n = int(&c, "SELECT sum(f((SELECT b FROM t))) FROM n")?;
                assert_eq!(n, 3000 * 120);
                Ok(())
            })?
        }
        "time_get_ref_of_large_text" => {
            let c = with_text(1, 1_000_000)?;
            let mut s = c.prepare("SELECT b FROM t")?;
            best(|| {
                let n = s.query_row([], |r| {
                    let mut n = 0;
                    for _ in 0..3000 {
                        n += r.get_ref(0)?.as_bytes()?.len();
                    }
                    Ok(n)
                })?;
                assert_eq!(n, 3_000_000_000);
                Ok(())
            })?
        }
        // the array of 100000 is bound once; each of the 300 scans reads one
        // of its elements
        "time_array_scanned_many_times" => {
            let c = with_text(300, 1)?;
            rusqlite::vtab::array::load_module(&c)?;
            let a: Vec<Value> = (0..100_000).map(Value::Integer).collect();
            let a = Rc::new(a);
            let sql = "SELECT count((SELECT value FROM rarray(?1) WHERE value >= n.i * 0 LIMIT 1))
                 FROM n";
            best(|| {
                let n: i64 = c.query_row(sql, [a.clone()], |r| r.get(0))?;
                assert_eq!(n, 300);
                Ok(())
            })?
        }
        "time_array_bound_many_times" => {
            let c = memory()?;
            rusqlite::vtab::array::load_module(&c)?;
            let a: Vec<Value> = (0..100_000).map(Value::Integer).collect();
            let a = Rc::new(a);
            let mut s = c.prepare("SELECT value FROM rarray(?1) LIMIT 1")?;
            best(|| {
                for _ in 0..500 {
                    let n: i64 = s.query_row([a.clone()], |r| r.get(0))?;
                    assert_eq!(n, 0);
                }
                Ok(())
            })?
        }
        // a deserialized database is one piece of memory: rusqlite lends it
        "time_serialize_memory_database" => {
            let mut c = with_text(1, 20_000_000)?;
            let bytes = c.serialize(MAIN_DB)?.to_vec();
            let mut d = memory()?;
            d.deserialize_read_exact(MAIN_DB, &bytes[..], bytes.len(), false)?;
            best(|| {
                for _ in 0..100 {
                    assert_eq!(d.serialize(MAIN_DB)?.len(), bytes.len());
                }
                Ok(())
            })?
        }
        // The same with smaller values and more calls, so that the original
        // needs over 50 ms: each statement is prepared and runs.
        "time_long_prepare_cached" => {
            let c = memory()?;
            c.set_prepared_statement_cache_capacity(20_000);
            let sql: Vec<String> = (0..20_000).map(|i| format!("SELECT {i}")).collect();
            best(|| {
                for _ in 0..5 {
                    for s in &sql {
                        let _: i64 = c.prepare_cached(s)?.query_row([], |r| r.get(0))?;
                    }
                }
                Ok(())
            })?
        }
        "time_long_function_ignores_argument" => {
            let c = with_text(1_500_000, 20_000)?;
            c.create_scalar_function("f", 1, utf8, |x| Ok(x.len() as i64))?;
            best(|| {
                let n = int(&c, "SELECT sum(f((SELECT b FROM t))) FROM n")?;
                assert_eq!(n, 1_500_000);
                Ok(())
            })?
        }
        "time_long_array_scanned" => {
            let c = with_text(400_000, 1)?;
            rusqlite::vtab::array::load_module(&c)?;
            let a: Vec<Value> = (0..1000).map(Value::Integer).collect();
            let a = Rc::new(a);
            let sql = "SELECT count((SELECT value FROM rarray(?1) WHERE value >= n.i * 0 LIMIT 1))
                 FROM n";
            best(|| {
                let n: i64 = c.query_row(sql, [a.clone()], |r| r.get(0))?;
                assert_eq!(n, 400_000);
                Ok(())
            })?
        }
        "time_long_array_bound" => {
            let c = memory()?;
            rusqlite::vtab::array::load_module(&c)?;
            let a: Vec<Value> = (0..1000).map(Value::Integer).collect();
            let a = Rc::new(a);
            let mut s = c.prepare("SELECT value FROM rarray(?1) LIMIT 1")?;
            best(|| {
                for _ in 0..100_000 {
                    let n: i64 = s.query_row([a.clone()], |r| r.get(0))?;
                    assert_eq!(n, 0);
                }
                Ok(())
            })?
        }
        "time_insert_small_rows" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(a, b)")?;
            best(|| {
                c.execute_batch("BEGIN")?;
                let mut s = c.prepare("INSERT INTO t VALUES(?1, ?2)")?;
                for i in 0..200_000 {
                    s.execute((i, "some text"))?;
                }
                drop(s);
                c.execute_batch("ROLLBACK")
            })?
        }
        _ => return Ok(None),
    }))
}

fn main() {
    main_with(run);
}
