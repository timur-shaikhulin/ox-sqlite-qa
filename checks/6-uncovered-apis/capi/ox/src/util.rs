#![allow(dead_code)]
use ox_sqlite::*;
use std::ffi::CString;

pub fn norm_err(code: i32, ext: i32, msg: Option<&str>) -> String {
    match msg {
        Some(m) => format!("err({code},{ext}:{m})"),
        None => format!("err({code},{ext})"),
    }
}

pub fn fmt_ox_err(e: &Error) -> String {
    norm_err(e.code, e.extended_code, e.message.as_deref())
}

pub fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for byte in b {
        use std::fmt::Write;
        let _ = write!(s, "{byte:02x}");
    }
    s
}

pub fn fnv1a(b: &[u8]) -> u64 {
    b.iter()
        .fold(0xcbf29ce484222325u64, |h, byte| (h ^ u64::from(*byte)).wrapping_mul(0x100000001b3))
}

pub fn open_mem(l: &mut Library) -> Handle<sqlite3> {
    l.sqlite3_open(c":memory:").expect("open :memory:")
}

pub fn exec_ok(l: &mut Library, db: Handle<sqlite3>, sql: &str) {
    let csql = CString::new(sql).unwrap();
    l.sqlite3_exec(db, &csql, None)
        .unwrap_or_else(|e| panic!("exec failed: {e:?} on {sql}"));
}

pub fn exec_res(l: &mut Library, db: Handle<sqlite3>, sql: &str) -> Result<(), String> {
    let csql = CString::new(sql).unwrap();
    l.sqlite3_exec(db, &csql, None).map_err(|e| fmt_ox_err(&e))
}

pub fn query_strs(l: &mut Library, db: Handle<sqlite3>, sql: &str) -> Result<Vec<Vec<String>>, String> {
    let (stmt_opt, _) = l
        .sqlite3_prepare_v2(db, Some(sql.as_bytes()))
        .map_err(|e| fmt_ox_err(&e))?;
    let stmt = match stmt_opt {
        Some(s) => s,
        None => return Ok(Vec::new()),
    };
    let cols = l.sqlite3_column_count(stmt);
    let mut rows = Vec::new();
    loop {
        match l.sqlite3_step(stmt) {
            Ok(Step::Row) => {
                let mut row = Vec::with_capacity(cols as usize);
                for i in 0..cols {
                    let ty = l.sqlite3_column_type(stmt, i);
                    if ty == Datatype::SQLITE_NULL {
                        row.push("NULL".to_string());
                    } else if ty == Datatype::SQLITE_BLOB {
                        let b = l.sqlite3_column_blob(stmt, i).unwrap_or(&[]);
                        row.push(format!("x'{}'", hex(b)));
                    } else {
                        let text = l.sqlite3_column_text(stmt, i).map(|c| c.to_bytes().to_vec());
                        let n = l.sqlite3_column_bytes(stmt, i) as usize;
                        match text {
                            None => row.push("NULL".to_string()),
                            Some(b) => {
                                let slice = if b.len() >= n { &b[..n] } else { &b[..] };
                                row.push(String::from_utf8_lossy(slice).into_owned());
                            }
                        }
                    }
                }
                rows.push(row);
            }
            Ok(Step::Done) => break,
            Err(e) => {
                let _ = l.sqlite3_finalize(stmt);
                return Err(fmt_ox_err(&e));
            }
        }
    }
    l.sqlite3_finalize(stmt).map_err(|e| fmt_ox_err(&e))?;
    Ok(rows)
}

pub fn fmt_val(l: &mut Library, v: Option<Handle<sqlite3_value>>) -> String {
    let Some(v) = v else {
        return "NONE".to_string();
    };
    let ty = l.sqlite3_value_type(v);
    if ty == Datatype::SQLITE_NULL {
        "NULL".to_string()
    } else if ty == Datatype::SQLITE_INTEGER {
        format!("I({})", l.sqlite3_value_int64(v))
    } else if ty == Datatype::SQLITE_FLOAT {
        format!("F({:?})", l.sqlite3_value_double(v))
    } else if ty == Datatype::SQLITE_TEXT {
        let b = l.sqlite3_value_text(v).map(|c| c.to_bytes().to_vec()).unwrap_or_default();
        format!("T('{}')", String::from_utf8_lossy(&b))
    } else if ty == Datatype::SQLITE_BLOB {
        let b = l.sqlite3_value_blob(v).unwrap_or(&[]);
        format!("B({})", hex(b))
    } else {
        format!("?({})", ty.0)
    }
}

pub fn fmt_rows(r: Result<Vec<Vec<String>>, String>) -> String {
    match r {
        Ok(rows) => rows.into_iter().map(|r| r.join("|")).collect::<Vec<_>>().join(";"),
        Err(e) => e,
    }
}
