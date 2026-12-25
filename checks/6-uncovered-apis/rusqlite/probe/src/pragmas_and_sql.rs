use crate::util::*;
use fallible_iterator::FallibleIterator;
use fallible_streaming_iterator::FallibleStreamingIterator;
use rusqlite::types::Value;
use rusqlite::{named_params, params, params_from_iter, Batch, Connection, OpenFlags, PrepFlags, Result, ToSql};
use std::path::Path;

pub const CASES: &[&str] = &[
    "pragma_query_and_value_schemas",
    "pragma_with_arg_and_multi_row",
    "pragma_update_and_check_all_types",
    "pragma_values_special_floats_and_blobs",
    "query_one_and_query_row_and_then",
    "stmt_insert_and_raw_methods",
    "rows_mapped_and_then_and_as_ref",
    "row_accessors_and_row_index",
    "value_ref_or_null_and_tosql_output",
    "params_macros_and_from_iter",
    "prepare_with_flags_and_open_flags",
    "cache_flush_and_db_meta",
];

#[derive(Debug)]
struct MyErr(String);
impl From<rusqlite::Error> for MyErr {
    fn from(e: rusqlite::Error) -> Self {
        MyErr(full(&e))
    }
}

pub fn run(case: &str, _dir: &Path) -> Result<Option<String>> {
    let out = match case {
        "pragma_query_and_value_schemas" => {
            let c = memory()?;
            c.execute_batch("ATTACH ':memory:' AS aux; CREATE TABLE main.t(a INT); CREATE TEMP TABLE tt(b INT); CREATE TABLE aux.u(c INT);")?;
            let one = |r: &rusqlite::Row<'_>| r.get::<_, i64>(0);
            let mut q_rows = Vec::new();
            c.pragma_query(None, "table_list", |r| {
                q_rows.push(format!("{}.{}", r.get::<_, String>(0)?, r.get::<_, String>(1)?));
                Ok(())
            })?;
            q_rows.sort();

            let v_none = val(c.pragma_query_value(None, "user_version", one));
            let v_main = val(c.pragma_query_value(Some("main"), "user_version", one));
            let v_temp = val(c.pragma_query_value(Some("temp"), "user_version", one));
            let v_aux = val(c.pragma_query_value(Some("aux"), "user_version", one));
            let o_none = val(c.pragma_query_one::<i64>(None, "user_version"));
            let o_empty = val(c.pragma_query_one::<i64>(None, "table_info(missing_tbl)"));
            let o_multi = val(c.pragma_query_one::<i64>(None, "table_list"));
            format!("q={q_rows:?} v=({v_none},{v_main},{v_temp},{v_aux}) one=({o_none},{o_empty},{o_multi})")
        }
        "pragma_with_arg_and_multi_row" => {
            let c = memory()?;
            c.execute_batch(
                "CREATE TABLE p(id INTEGER PRIMARY KEY);
                 CREATE TABLE ch(id INTEGER PRIMARY KEY, pid INT REFERENCES p(id), x TEXT DEFAULT 'hi');",
            )?;
            let mut cols = Vec::new();
            c.pragma(None, "table_info", "ch", |r| {
                cols.push(format!("{}:{}", r.get::<_, String>(1)?, r.get::<_, String>(2)?));
                Ok(())
            })?;
            let mut fks = Vec::new();
            c.pragma(Some("main"), "foreign_key_list", "ch", |r| {
                fks.push(format!("{}->{}", r.get::<_, String>(3)?, r.get::<_, String>(2)?));
                Ok(())
            })?;
            let mut empty = Vec::new();
            c.pragma(None, "table_info", "nonexistent", |r| {
                empty.push(r.get::<_, String>(1)?);
                Ok(())
            })?;
            format!("cols={cols:?} fks={fks:?} empty={empty:?}")
        }
        "pragma_update_and_check_all_types" => {
            let c = memory()?;
            let r1 = val(c.pragma_update(None, "user_version", 42));
            let c1 = val(c.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0)));
            let r2 = val(c.pragma_update_and_check(Some("main"), "user_version", 77, |r| r.get::<_, i64>(0)));
            let r3 = val(c.pragma_update_and_check(None, "journal_mode", "memory", |r| r.get::<_, String>(0)));
            let r4 = val(c.pragma_update(None, "application_id", -123));
            let c4 = val(c.pragma_query_value(None, "application_id", |r| r.get::<_, i64>(0)));
            let r_null = val(c.pragma_update(None, "user_version", Option::<i64>::None));
            let r_bad_schema = val(c.pragma_query_value(Some(""), "user_version", |r| r.get::<_, i64>(0)));
            let r_bad_ident = val(c.pragma_update(Some("bad schema"), "user_version", 1));
            let r_bad_p = val(c.pragma_update(None, "user;version", 1));
            format!("r1={r1}:{c1} r2={r2} r3={r3} r4={r4}:{c4} null={r_null} bad=({r_bad_schema},{r_bad_ident},{r_bad_p})")
        }
        "pragma_values_special_floats_and_blobs" => {
            let c = memory()?;
            let mut res = Vec::new();
            res.push(val(c.pragma_update(None, "user_version", 1.5f64)));
            res.push(val(c.pragma_update(None, "user_version", f64::NAN)));
            res.push(val(c.pragma_update(None, "user_version", f64::INFINITY)));
            res.push(val(c.pragma_update(None, "user_version", &b"abc"[..])));
            res.push(val(c.pragma_update(None, "user_version", rusqlite::blob::ZeroBlob(4))));
            res.push(val(c.pragma_update(None, "encoding", "UTF-8")));
            res.push(val(c.pragma_update(None, "temp_store", "a'b")));
            res.join(" | ")
        }
        "query_one_and_query_row_and_then" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT); INSERT INTO t VALUES(1,'a'),(2,'b');")?;
            let q0 = val(c.query_one("SELECT v FROM t WHERE id=99", [], |r| r.get::<_, String>(0)));
            let q1 = val(c.query_one("SELECT v FROM t WHERE id=1", [], |r| r.get::<_, String>(0)));
            let q2 = val(c.query_one("SELECT v FROM t ORDER BY id", [], |r| r.get::<_, String>(0)));

            let mut st = c.prepare("SELECT v FROM t WHERE id=?1")?;
            let sq1 = val(st.query_one([2], |r| r.get::<_, String>(0)));
            let sq0 = val(st.query_one([99], |r| r.get::<_, String>(0)));

            let at_ok: std::result::Result<i64, MyErr> = c.query_row_and_then("SELECT '42'", [], |r| {
                let s: String = r.get(0)?;
                s.parse::<i64>().map_err(|e| MyErr(e.to_string()))
            });
            let at_err: std::result::Result<i64, MyErr> = c.query_row_and_then("SELECT 'abc'", [], |r| {
                let s: String = r.get(0)?;
                s.parse::<i64>().map_err(|e| MyErr(e.to_string()))
            });
            let at_missing: std::result::Result<i64, MyErr> = c.query_row_and_then("SELECT '1' WHERE 0", [], |r| Ok(r.get::<_, i64>(0)?));
            format!("q=({q0},{q1},{q2}) sq=({sq1},{sq0}) at=({at_ok:?},{at_err:?},{at_missing:?})")
        }
        "stmt_insert_and_raw_methods" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, a INT, b TEXT);")?;
            let mut st_ins = c.prepare("INSERT INTO t(a, b) VALUES(?1, ?2)")?;
            let i1 = val(st_ins.insert((10, "x")));
            let i2 = val(st_ins.insert((20, "y")));
            let mut st_multi = c.prepare("UPDATE t SET a = a + 1")?;
            let im = val(st_multi.insert([]));
            let mut st_zero = c.prepare("UPDATE t SET a = a + 1 WHERE id = 999")?;
            let iz = val(st_zero.insert([]));

            let mut st_raw = c.prepare("INSERT INTO t(a, b) VALUES(:a, :b)")?;
            let idx_a = st_raw.parameter_index(":a")?.unwrap();
            let idx_b = st_raw.parameter_index(":b")?.unwrap();
            st_raw.raw_bind_parameter(idx_a, 30)?;
            st_raw.raw_bind_parameter(idx_b, "z")?;
            let re = st_raw.raw_execute()?;

            let mut st_rq = c.prepare("SELECT id, a, b FROM t WHERE a >= ?1 ORDER BY id")?;
            st_rq.raw_bind_parameter(1, 20)?;
            let mut rows = st_rq.raw_query();
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                out.push((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?));
            }
            format!("ins=({i1},{i2},{im},{iz}) re={re} out={out:?}")
        }
        "rows_mapped_and_then_and_as_ref" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES(1),(2),(3);")?;
            let mut st = c.prepare("SELECT x FROM t ORDER BY x")?;
            let mut mv = Vec::new();
            {
                let mut m = st.query([])?.mapped(|r| r.get::<_, i64>(0).map(|v| v * 10));
                while let Some(v) = m.next() {
                    mv.push(v?);
                }
            }
            let (a1, a2) = {
                let mut at = st.query([])?.and_then(|r| -> std::result::Result<i64, MyErr> {
                    let x: i64 = r.get(0)?;
                    if x == 2 { Err(MyErr("two".into())) } else { Ok(x) }
                });
                (format!("{:?}", at.next()), format!("{:?}", at.next()))
            };

            let mut raw = st.query([])?;
            let has_stmt = raw.as_ref().map(|s| s.column_count()).unwrap_or(0);
            raw.advance()?;
            let first = raw.get().map(|r| r.get_unwrap::<_, i64>(0));
            raw.advance()?;
            let second = raw.get().map(|r| r.get_unwrap::<_, i64>(0));
            format!("mv={mv:?} at=({a1},{a2}) has={has_stmt} f={first:?} s={second:?}")
        }
        "row_accessors_and_row_index" => {
            let c = memory()?;
            let mut st = c.prepare("SELECT 10 AS col, 20 AS col, 'hi' AS txt, NULL AS n")?;
            let mut rows = st.query([])?;
            let r = rows.next()?.unwrap();
            let r0 = r.get_ref(0)?;
            let r_txt = r.get_ref("txt")?;
            let r_col = val(r.get::<_, i64>("col"));
            let r_col_cap = val(r.get::<_, i64>("COL"));
            let r_miss = val(r.get::<_, i64>("nope"));
            let r_oob = val(r.get::<_, i64>(9));
            let u_ref = format!("{:?}", r.get_ref_unwrap("txt"));
            let u_val: i64 = r.get_unwrap(0);
            format!("r0={r0:?} rt={r_txt:?} col=({r_col},{r_col_cap}) miss={r_miss} oob={r_oob} u=({u_ref},{u_val})")
        }
        "value_ref_or_null_and_tosql_output" => {
            let c = memory()?;
            let mut st = c.prepare("SELECT 42, 3.5, 'txt', x'deadbeef', NULL")?;
            let mut rows = st.query([])?;
            let r = rows.next()?.unwrap();
            let v0 = r.get_ref(0)?;
            let v1 = r.get_ref(1)?;
            let v2 = r.get_ref(2)?;
            let v3 = r.get_ref(3)?;
            let v4 = r.get_ref(4)?;

            let checks = format!(
                "i=({:?},{:?},{:?}) f=({:?},{:?}) s=({:?},{:?}) b=({:?},{:?},{:?})",
                v0.as_i64(),
                v0.as_i64_or_null(),
                v4.as_i64_or_null(),
                v1.as_f64_or_null(),
                v4.as_f64_or_null(),
                v2.as_str_or_null(),
                v4.as_str_or_null(),
                v3.as_bytes_or_null().map(|x| x.map(|s| s.len())),
                v3.as_blob_or_null().map(|x| x.map(|s| s.len())),
                v4.as_blob_or_null().map(|x| x.map(|s| s.len())),
            );
            let z = rusqlite::blob::ZeroBlob(5);
            let n_val = Value::Integer(99);
            let b_val: &[u8] = b"borrowed";
            let b_str = "borrowed";
            let outs: [&dyn ToSql; 4] = [&b_str, &n_val, &z, &b_val];
            let q: (String, i64, Vec<u8>, Vec<u8>) = c.query_row(
                "SELECT ?1, ?2, ?3, ?4",
                params_from_iter(outs),
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?;
            format!("{checks} q=({},{},{:?},{:?})", q.0, q.1, q.2, q.3)
        }
        "params_macros_and_from_iter" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(a INT, b TEXT, c REAL);")?;
            c.execute("INSERT INTO t VALUES(?1, ?2, ?3)", params![1, "one", 1.5])?;
            c.execute("INSERT INTO t VALUES(:a, :b, :c)", named_params! { ":a": 2, ":b": "two", ":c": 2.5 })?;
            let iter_vals = vec![Value::Integer(3), Value::Text("three".into()), Value::Real(3.5)];
            c.execute("INSERT INTO t VALUES(?1, ?2, ?3)", params_from_iter(iter_vals))?;

            let sql = " -- comment\n ; INSERT INTO t VALUES(4,'four',4.5); SELECT sum(a) FROM t;  ";
            let mut batch = Batch::new(&c, sql);
            let mut out = Vec::new();
            while let Some(mut stmt) = batch.next()? {
                let mut rows = stmt.query([])?;
                if let Some(row) = rows.next()? {
                    out.push(format!("sum={}", row.get::<_, i64>(0)?));
                } else {
                    out.push("exec".to_string());
                }
            }
            format!("{out:?}")
        }
        "prepare_with_flags_and_open_flags" => {
            let c = Connection::open_in_memory_with_flags(
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
            )?;
            c.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES(5);")?;
            let st = c.prepare_with_flags("SELECT x FROM t", PrepFlags::SQLITE_PREPARE_PERSISTENT)?;
            let val_ok = st.readonly();
            let r_nv = val(c.prepare_with_flags("SELECT * FROM sqlite_dbpage", PrepFlags::SQLITE_PREPARE_NO_VTAB).map(|s| s.column_count()));

            let c_ro = Connection::open_in_memory_with_flags(OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let r_ro_w = val(c_ro.execute("CREATE TABLE a(x)", []));
            format!("ro={val_ok} nv={r_nv} mem_ro={r_ro_w}")
        }
        "cache_flush_and_db_meta" => {
            let c = memory()?;
            c.execute_batch(
                "ATTACH ':memory:' AS aux;
                 CREATE TABLE main.t(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL);
                 CREATE TEMP TABLE tt(k INT);
                 CREATE TABLE aux.u(z INT);",
            )?;
            c.flush_prepared_statement_cache();
            let ex = [
                c.table_exists(None, "t")?,
                c.table_exists(Some("temp"), "tt")?,
                c.table_exists(Some("aux"), "u")?,
                c.table_exists(Some("main"), "nope")?,
                c.column_exists(None, "t", "name")?,
                c.column_exists(None, "t", "nope")?,
            ];
            let st = c.prepare("SELECT id AS aliased_id, name, id + 1 FROM t")?;
            let cols: Vec<_> = st
                .columns()
                .map(|col| format!("{}:{:?}", col.name(), col.decl_type()))
                .collect();
            let meta0 = st.column_metadata(0)?.map(|(db, tb, org, dt, cs, nn, pk, ai)| {
                format!("{db:?}/{tb:?}/{org:?}/{dt:?}/{cs:?}/{nn}/{pk}/{ai}")
            });
            let meta2 = st.column_metadata(2)?.map(|(db, _, _, _, _, _, _, _)| format!("{db:?}"));
            format!("ex={ex:?} cols={cols:?} m0={meta0:?} m2={meta2:?}")
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}
