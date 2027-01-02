use crate::util::{full, memory, val};
use rusqlite::blob::ZeroBlob;
use rusqlite::functions::FunctionFlags;
use rusqlite::types::{Value, ValueRef};
use rusqlite::{params, Result};
use std::path::Path;
use std::rc::Rc;

pub const CASES: &[&str] = &[
    "arr_rebind_and_mutate",
    "arr_edge_values",
    "arr_prepare_cached_drop",
    "arr_invalid_bind_index",
    "fn_text_encodings_and_nuls",
    "fn_text_invalid_utf8_and_surrogates",
    "fn_text_empty_and_static_result",
];

fn fmt_raw(v: ValueRef<'_>) -> String {
    match v {
        ValueRef::Null => "Null".into(),
        ValueRef::Integer(i) => format!("I({i})"),
        ValueRef::Real(f) => format!("R({:?}/{:016x})", f, f.to_bits()),
        ValueRef::Text(b) => format!("T({b:?})"),
        ValueRef::Blob(b) => format!("B({b:?})"),
    }
}

pub fn run(case: &str, _dir: &Path) -> Result<Option<String>> {
    let out = match case {
        "arr_rebind_and_mutate" => {
            let c = memory()?;
            rusqlite::vtab::array::load_module(&c)?;
            let mut a1 = Rc::new((0..500).map(|i| Value::from(format!("v{i}"))).collect::<Vec<_>>());
            let mut s = c.prepare("SELECT value FROM rarray(?1) LIMIT 1")?;
            let r1: String = s.query_row([a1.clone()], |r| r.get(0))?;
            let r2: String = s.query_row([a1.clone()], |r| r.get(0))?;
            let old = a1.clone();
            Rc::make_mut(&mut a1)[0] = Value::from("new".to_owned());
            let r3: String = s.query_row([a1.clone()], |r| r.get(0))?;
            let r4: String = s.query_row([old.clone()], |r| r.get(0))?;
            let sc1 = Rc::strong_count(&a1);
            s.clear_bindings();
            let sc2 = Rc::strong_count(&old);
            let mut old = old;
            let got_mut = Rc::get_mut(&mut old).is_some();
            if let Some(v) = Rc::get_mut(&mut old) {
                v[0] = Value::from("again".to_owned());
            }
            let r5: String = s.query_row([old.clone()], |r| r.get(0))?;
            drop(s);

            let mut s2 = c.prepare(
                "SELECT (SELECT value FROM rarray(?1) LIMIT 1) || '|' || (SELECT value FROM rarray(?2) LIMIT 1)",
            )?;
            let mut pairs = Vec::new();
            for (x, y) in [(&old, &a1), (&a1, &old), (&old, &old)] {
                pairs.push(s2.query_row([x.clone(), y.clone()], |r| r.get::<_, String>(0))?);
            }
            drop(s2);
            format!(
                "r={r1}/{r2}/{r3}/{r4}/{r5} sc={sc1}/{sc2}/{} gm={got_mut} pairs={}",
                Rc::strong_count(&old) + Rc::strong_count(&a1),
                pairs.join(",")
            )
        }
        "arr_edge_values" => {
            let c = memory()?;
            rusqlite::vtab::array::load_module(&c)?;
            let empty = Rc::new(Vec::<Value>::new());
            let empty_cnt: i64 = c.query_row("SELECT count(*) FROM rarray(?1)", [empty], |r| r.get(0))?;
            let edge = Rc::new(vec![
                Value::Null,
                Value::Integer(i64::MIN),
                Value::Integer(0),
                Value::Integer(i64::MAX),
                Value::Real(0.0),
                Value::Real(-0.0),
                Value::Real(f64::NAN),
                Value::Real(f64::INFINITY),
                Value::Real(f64::NEG_INFINITY),
                Value::Text(String::new()),
                Value::Text("a\0b".into()),
                Value::Text("\0".into()),
                Value::Blob(Vec::new()),
                Value::Blob(vec![0, 1, 255]),
            ]);
            let mut s = c.prepare("SELECT rowid, typeof(value), value FROM rarray(?1) ORDER BY rowid")?;
            let rows = s.query_map([edge], |r| {
                let id: i64 = r.get(0)?;
                let ty: String = r.get(1)?;
                let raw = fmt_raw(r.get_ref(2)?);
                Ok(format!("{id}:{ty}:{raw}"))
            })?;
            let mut items = Vec::new();
            for r in rows {
                items.push(r?);
            }
            format!("empty={empty_cnt} items=[{}]", items.join(" ; "))
        }
        "arr_prepare_cached_drop" => {
            let c = memory()?;
            rusqlite::vtab::array::load_module(&c)?;
            let mut arr = Rc::new(vec![Value::from(10i64), Value::from(20i64)]);
            let sum: i64 = {
                let mut cs = c.prepare_cached("SELECT sum(value) FROM rarray(?1)")?;
                cs.query_row([arr.clone()], |r| r.get(0))?
            };
            let sc_after_drop = Rc::strong_count(&arr);
            let gm_after_drop = Rc::get_mut(&mut arr).is_some();
            c.flush_prepared_statement_cache();
            let sc_after_flush = Rc::strong_count(&arr);
            let gm_after_flush = Rc::get_mut(&mut arr).is_some();
            format!("sum={sum} drop=({sc_after_drop},{gm_after_drop}) flush=({sc_after_flush},{gm_after_flush})")
        }
        "arr_invalid_bind_index" => {
            let c = memory()?;
            rusqlite::vtab::array::load_module(&c)?;
            let arr = Rc::new(vec![Value::from(1i64)]);
            let mut s = c.prepare("SELECT value FROM rarray(?1)")?;
            let e0 = val(s.raw_bind_parameter(0, arr.clone()));
            let e2 = val(s.raw_bind_parameter(2, arr.clone()));
            let e_max = val(s.raw_bind_parameter(usize::MAX, arr.clone()));
            let sc_before = Rc::strong_count(&arr);
            drop(s);
            let sc_after = Rc::strong_count(&arr);
            format!("e0={e0} e2={e2} emax={e_max} sc={sc_before}->{sc_after}")
        }
        "fn_text_encodings_and_nuls" => {
            let mut out = Vec::new();
            for enc in ["UTF-8", "UTF-16le", "UTF-16be"] {
                let c = memory()?;
                c.execute_batch(&format!("PRAGMA encoding = '{enc}'; CREATE TABLE t(a)"))?;
                for name in ["f", "g"] {
                    c.create_scalar_function(name, 1, FunctionFlags::SQLITE_UTF8, |x| {
                        Ok(fmt_raw(x.get_raw(0)))
                    })?;
                }
                c.create_scalar_function("pass_after_read", 1, FunctionFlags::SQLITE_UTF8, |x| {
                    let _ = fmt_raw(x.get_raw(0));
                    Ok(x.get_arg(0))
                })?;
                let mut parts = Vec::new();
                for text in ["", "a", "\u{e4}\u{20ac}\u{1f600}", "nul\0in it", "\0"] {
                    c.execute("DELETE FROM t", [])?;
                    c.execute("INSERT INTO t VALUES(?1)", [text])?;
                    let row = c.query_row(
                        "SELECT f(a), g(a), f(?1), pass_after_read(a) FROM t",
                        [text],
                        |r| {
                            Ok(format!(
                                "{}/{}/{}/{}",
                                r.get::<_, String>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, String>(2)?,
                                fmt_raw(r.get_ref(3)?)
                            ))
                        },
                    )?;
                    parts.push(row);
                }
                for sql in [
                    "SELECT f(substr('abcdef', 2, 3))",
                    "SELECT f(CAST(12 AS TEXT))",
                    "SELECT f(x'')",
                    "SELECT f(x'6100')",
                    "SELECT pass_after_read(CAST('hi' AS TEXT))",
                ] {
                    parts.push(c.query_row(sql, [], |r| Ok(fmt_raw(r.get_ref(0)?)))?);
                }
                out.push(format!("{enc}=[{}]", parts.join(" | ")));
            }
            out.join(" ; ")
        }
        "fn_text_invalid_utf8_and_surrogates" => {
            let mut out = Vec::new();
            for (enc, hex_lit) in [
                ("UTF-8", "x'fffe61'"),
                ("UTF-16le", "x'00d86100'"),
                ("UTF-16be", "x'd8000061'"),
            ] {
                let c = memory()?;
                c.execute_batch(&format!("PRAGMA encoding = '{enc}';"))?;
                c.create_scalar_function("fraw", 1, FunctionFlags::SQLITE_UTF8, |x| {
                    Ok(fmt_raw(x.get_raw(0)))
                })?;
                c.create_scalar_function("fstr", 1, FunctionFlags::SQLITE_UTF8, |x| {
                    match x.get::<String>(0) {
                        Ok(s) => Ok(format!("Ok({:?})", s.as_bytes())),
                        Err(e) => Ok(full(&e)),
                    }
                })?;
                let sql_raw = format!("SELECT fraw(CAST({hex_lit} AS TEXT))");
                let sql_str = format!("SELECT fstr(CAST({hex_lit} AS TEXT))");
                let sql_row = format!("SELECT CAST({hex_lit} AS TEXT)");
                let r_raw: String = c.query_row(&sql_raw, [], |r| r.get(0)).unwrap_or_else(|e| full(&e));
                let r_str: String = c.query_row(&sql_str, [], |r| r.get(0)).unwrap_or_else(|e| full(&e));
                let r_ref = c
                    .query_row(&sql_row, [], |r| Ok(fmt_raw(r.get_ref(0)?)))
                    .unwrap_or_else(|e| full(&e));
                let r_get = val(c.query_row(&sql_row, [], |r| r.get::<_, String>(0)));
                out.push(format!("{enc}:raw={r_raw},fstr={r_str},ref={r_ref},get={r_get}"));
            }
            out.join(" ; ")
        }
        "fn_text_empty_and_static_result" => {
            let c = memory()?;
            c.create_scalar_function("ret_val", 1, FunctionFlags::SQLITE_UTF8, |x| {
                let k: i64 = x.get(0)?;
                Ok(match k {
                    0 => Value::Text(String::new()),
                    1 => Value::Text("a\0b".into()),
                    2 => Value::Blob(Vec::new()),
                    3 => Value::Text("\0".into()),
                    _ => Value::Blob(vec![0, 1, 2]),
                })
            })?;
            c.create_scalar_function("ret_zb", 1, FunctionFlags::SQLITE_UTF8, |x| {
                let k: i64 = x.get(0)?;
                Ok(ZeroBlob(if k == 0 { 0 } else { 5 }))
            })?;
            let mut parts = Vec::new();
            for k in 0..=4 {
                let s = c.query_row(
                    "SELECT typeof(ret_val(?1)), length(ret_val(?1)), hex(CAST(ret_val(?1) AS BLOB)), ret_val(?1)",
                    params![k],
                    |r| {
                        Ok(format!(
                            "{}:{}:{}:{}",
                            r.get::<_, String>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, String>(2)?,
                            fmt_raw(r.get_ref(3)?)
                        ))
                    },
                )?;
                parts.push(format!("{k}=[{s}]"));
            }
            for k in 0..=1 {
                let s = c.query_row(
                    "SELECT typeof(ret_zb(?1)), length(ret_zb(?1))",
                    params![k],
                    |r| Ok(format!("{}:{}", r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
                )?;
                parts.push(format!("zb{k}=[{s}]"));
            }
            parts.join(" ; ")
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}
