use crate::util::*;
use rusqlite::backup::{Backup, StepResult};
use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::types::{FromSqlError, Null, Value};
use rusqlite::vtab::{array, series};
use rusqlite::{Connection, OpenFlags, Result, StatementStatus};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

pub const CASES: &[&str] = &[
    "carray_vec_and_rc_types",
    "series_vtab_ranges",
    "trace_v2_events_and_clear",
    "backup_progress_and_finish",
    "named_param_positional_mixed",
    "stmt_status_and_reset",
    "cache_capacity_and_prepare_cached",
    "null_and_option_params_columns",
    "conn_open_flags_uri_and_busy_handler",
    "stmt_expanded_sql_bindings_and_reset",
];

pub fn run(case: &str, dir: &Path) -> Result<Option<String>> {
    let out = match case {
        "carray_vec_and_rc_types" => {
            let c = memory()?;
            array::load_module(&c)?;
            let arr_i: array::Array = Rc::new(vec![Value::Integer(30), Value::Integer(10), Value::Integer(20)]);
            let mut st = c.prepare("SELECT value FROM rarray(?1) ORDER BY value")?;
            let r_i: Vec<i64> = st.query_map([arr_i.clone()], |r| r.get(0))?.collect::<Result<_>>()?;

            let arr_mix: array::Array = Rc::new(vec![
                Value::Text("hi".into()),
                Value::Real(2.5),
                Value::Blob(vec![0xab, 0xcd]),
                Value::Null,
            ]);
            let r_mix: Vec<String> = c
                .prepare("SELECT typeof(value)||':'||coalesce(quote(value),'NULL') FROM rarray(?1)")?
                .query_map([arr_mix.clone()], |r| r.get(0))?
                .collect::<Result<_>>()?;

            let empty: array::Array = Rc::new(Vec::new());
            let r_emp: i64 = c.query_row("SELECT count(*) FROM rarray(?1)", [empty.clone()], |r| r.get(0))?;
            format!("i={r_i:?} mix={r_mix:?} emp={r_emp}")
        }
        "series_vtab_ranges" => {
            let c = memory()?;
            series::load_module(&c)?;
            let q1: Vec<i64> = c.prepare("SELECT value FROM generate_series(1, 10, 3)")?.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
            let q2: Vec<i64> = c.prepare("SELECT value FROM generate_series(5, 1, -2)")?.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
            let q3: Vec<i64> = c.prepare("SELECT value FROM generate_series(5, 1, 1)")?.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
            let q4: Vec<i64> = c.prepare("SELECT value FROM generate_series(2, 4)")?.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
            format!("q1={q1:?} q2={q2:?} q3={q3:?} q4={q4:?}")
        }
        "trace_v2_events_and_clear" => {
            let mut c = memory()?;
            let l = log();
            let lcb = l.clone();
            c.trace_v2(
                TraceEventCodes::SQLITE_TRACE_STMT | TraceEventCodes::SQLITE_TRACE_ROW | TraceEventCodes::SQLITE_TRACE_CLOSE,
                Some(move |ev: TraceEvent<'_>| match ev {
                    TraceEvent::Stmt(s, txt) => push(&lcb, format!("stmt:{}:{}", s.sql(), txt)),
                    TraceEvent::Row(s) => push(&lcb, format!("row:{}", s.sql())),
                    TraceEvent::Profile(s, _) => push(&lcb, format!("prof:{}", s.sql())),
                    TraceEvent::Close(_) => push(&lcb, "close"),
                    _ => push(&lcb, "other"),
                }),
            )?;
            let x: i64 = c.query_row("SELECT ?1 + 1", [41], |r| r.get(0))?;
            let e1 = take(&l);
            c.trace_v2(TraceEventCodes::empty(), None::<fn(TraceEvent<'_>)>)?;
            let y: i64 = c.query_row("SELECT 99", [], |r| r.get(0))?;
            let e2 = take(&l);
            format!("x={x} y={y} e1={e1} e2={e2}")
        }
        "backup_progress_and_finish" => {
            let src = memory()?;
            src.execute_batch(
                "CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);
                 WITH RECURSIVE r(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM r WHERE i<25)
                 INSERT INTO t SELECT i, zeroblob(3000) FROM r;",
            )?;
            let mut dst = memory()?;
            {
                let bk = Backup::new(&src, &mut dst)?;
                let mut steps = Vec::new();
                loop {
                    let sr = bk.step(3)?;
                    let p = bk.progress();
                    steps.push(format!("{}:{}/{}", matches!(sr, StepResult::Done), p.remaining, p.pagecount));
                    if matches!(sr, StepResult::Done) {
                        break;
                    }
                }
                drop(bk);
                let cnt = int(&dst, "SELECT count(*) FROM t")?;
                let mut dst2 = memory()?;
                let bk2 = Backup::new(&src, &mut dst2)?;
                bk2.run_to_completion(5, Duration::ZERO, None)?;
                drop(bk2);
                let cnt2 = int(&dst2, "SELECT count(*) FROM t")?;
                return Ok(Some(format!("cnt=({cnt},{cnt2}) steps={steps:?}")));
            }
        }
        "named_param_positional_mixed" => {
            let c = memory()?;
            let st = c.prepare("SELECT ?1, :a, @b, $c, ?1")?;
            let pc = st.parameter_count();
            let mut names = Vec::new();
            for i in 1..=pc {
                names.push(format!("{i}:{:?}", st.parameter_name(i)));
            }
            let idx_c = st.parameter_index("$c")?;
            let idx_miss = st.parameter_index(":nope")?;
            drop(st);
            let row: (i64, String, i64, i64, i64) = c.query_row(
                "SELECT ?1, :a, @b, $c, ?1",
                rusqlite::named_params! { ":a": "hi", "@b": 20, "$c": 30 },
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            ).unwrap_or((-1, "err".into(), 0, 0, 0));
            let row2: (i64, String) = c.query_row(
                "SELECT :x, :y",
                &[(":x", &7i64 as &dyn rusqlite::ToSql), (":y", &"ok")],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            format!("pc={pc} names={names:?} idxs=({idx_c:?},{idx_miss:?}) r1={row:?} r2={row2:?}")
        }
        "stmt_status_and_reset" => {
            let c = memory()?;
            c.execute_batch(
                "CREATE TABLE t(id INTEGER PRIMARY KEY, x INT);
                 WITH RECURSIVE r(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM r WHERE i<40)
                 INSERT INTO t SELECT i, 50 - i FROM r;",
            )?;
            let mut st = c.prepare("SELECT x FROM t ORDER BY x")?;
            let _: Vec<i64> = st.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
            let fs1 = st.get_status(StatementStatus::FullscanStep);
            let so1 = st.get_status(StatementStatus::Sort);
            let ai1 = st.get_status(StatementStatus::AutoIndex);
            let run1 = st.get_status(StatementStatus::Run);
            let vm1 = st.get_status(StatementStatus::VmStep);
            let prev_fs = st.reset_status(StatementStatus::FullscanStep);
            let fs2 = st.get_status(StatementStatus::FullscanStep);
            format!("fs=({fs1},{prev_fs},{fs2}) sort={so1} ai={ai1} run={run1} vm_pos={}", vm1 > 0)
        }
        "cache_capacity_and_prepare_cached" => {
            let c = memory()?;
            c.set_prepared_statement_cache_capacity(2);
            for _ in 0..3 {
                let mut s1 = c.prepare_cached("SELECT 1")?;
                let _: i64 = s1.query_row([], |r| r.get(0))?;
                let mut s2 = c.prepare_cached("SELECT 2")?;
                let _: i64 = s2.query_row([], |r| r.get(0))?;
            }
            let r_s1 = c.prepare_cached("SELECT 1")?.get_status(StatementStatus::Run);
            let _ = c.prepare_cached("SELECT 3")?.query_row([], |r| r.get::<_, i64>(0))?;
            // SELECT 1 or 2 evicted when cap=2 and 3rd added
            let r_after = c.prepare_cached("SELECT 1")?.get_status(StatementStatus::Run);
            c.set_prepared_statement_cache_capacity(0);
            let r_zero = c.prepare_cached("SELECT 1")?.get_status(StatementStatus::Run);
            format!("runs=({r_s1},{r_after},{r_zero})")
        }
        "null_and_option_params_columns" => {
            let c = memory()?;
            let (a, b, d, e): (Option<i64>, Option<String>, Option<i64>, Option<Vec<u8>>) = c.query_row(
                "SELECT ?1, ?2, ?3, ?4",
                (Null, Option::<String>::None, Some(7i64), Some(vec![1u8, 2])),
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;
            let bad_t: std::result::Result<i64, _> = c.query_row("SELECT 'not_int'", [], |r| r.get(0));
            let bad_oob: std::result::Result<i64, _> = c.query_row("SELECT 1", [], |r| r.get(5));
            let bad_rng = c.query_row("SELECT 9999999999999", [], |r| r.get::<_, i8>(0));
            let is_inv = matches!(bad_t, Err(rusqlite::Error::InvalidColumnType(_, _, _)));
            let is_oob = matches!(bad_oob, Err(rusqlite::Error::InvalidColumnIndex(5)));
            let is_rng = matches!(
                bad_rng,
                Err(rusqlite::Error::IntegralValueOutOfRange(_, _))
                    | Err(rusqlite::Error::InvalidColumnType(_, _, _))
            );
            let fse = matches!(FromSqlError::OutOfRange(1), FromSqlError::OutOfRange(_));
            format!("vals=({a:?},{b:?},{d:?},{e:?}) errs=({is_inv},{is_oob},{is_rng},{fse})")
        }
        "conn_open_flags_uri_and_busy_handler" => {
            let p = dir.join("uri.db");
            let mut c1 = Connection::open_with_flags(&p, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_URI)?;
            c1.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES(1);")?;

            let uri = format!("file:{}?mode=ro", p.display());
            let c_ro = Connection::open_with_flags(&uri, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI)?;
            let q_ro = int(&c_ro, "SELECT x FROM t")?;
            let w_ro = val(c_ro.execute("INSERT INTO t VALUES(2)", []));

            let cnt = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(0));
            let cnt2 = cnt.clone();
            c1.busy_handler(Some(move |n| {
                cnt2.store(n, std::sync::atomic::Ordering::SeqCst);
                false
            }))?;
            c1.busy_handler(None::<fn(i32) -> bool>)?;
            c1.busy_timeout(Duration::from_millis(50))?;
            format!("q={q_ro} w={w_ro} cnt={}", cnt.load(std::sync::atomic::Ordering::SeqCst))
        }
        "stmt_expanded_sql_bindings_and_reset" => {
            let c = memory()?;
            let mut st = c.prepare("SELECT ?1, ?2")?;
            st.raw_bind_parameter(1, 10)?;
            st.raw_bind_parameter(2, "abc")?;
            let exp1 = st.expanded_sql();
            let row1: (Option<i64>, Option<String>) = {
                let mut rows = st.raw_query();
                let r = rows.next()?.unwrap();
                (r.get(0)?, r.get(1)?)
            };
            st.clear_bindings();
            let exp2 = st.expanded_sql();
            let row2: (Option<i64>, Option<String>) = {
                let mut rows = st.raw_query();
                let r = rows.next()?.unwrap();
                (r.get(0)?, r.get(1)?)
            };
            let is_exp = st.is_explain();
            let ro = st.readonly();
            format!("exp=({exp1:?},{exp2:?}) r1={row1:?} r2={row2:?} meta=({is_exp:?},{ro})")
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}
