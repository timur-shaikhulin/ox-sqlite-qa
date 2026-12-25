#![allow(dead_code)]
use libsqlite3_sys::*;
use std::ffi::{c_char, c_int, CStr, CString};
use std::ptr::null_mut;

pub fn norm_err(code: i32, ext: i32, msg: Option<&str>) -> String {
    match msg {
        Some(m) => format!("err({code},{ext}:{m})"),
        None => format!("err({code},{ext})"),
    }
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

pub unsafe fn cstr_opt(p: *const c_char) -> Option<String> {
    if p.is_null() {
        None
    } else {
        Some(CStr::from_ptr(p).to_string_lossy().into_owned())
    }
}

pub unsafe fn db_err(db: *mut sqlite3, rc: c_int) -> String {
    if db.is_null() {
        let msg = cstr_opt(sqlite3_errstr(rc));
        norm_err(rc, rc, msg.as_deref())
    } else {
        let ext = sqlite3_extended_errcode(db);
        let msg = cstr_opt(sqlite3_errmsg(db));
        norm_err(rc, ext, msg.as_deref())
    }
}

pub unsafe fn open_mem() -> *mut sqlite3 {
    let mut db = null_mut();
    let rc = sqlite3_open(c":memory:".as_ptr(), &mut db);
    assert_eq!(rc, SQLITE_OK);
    db
}

pub unsafe fn exec_ok(db: *mut sqlite3, sql: &str) {
    let csql = CString::new(sql).unwrap();
    let mut err: *mut c_char = null_mut();
    let rc = sqlite3_exec(db, csql.as_ptr(), None, null_mut(), &mut err);
    if rc != SQLITE_OK {
        let msg = cstr_opt(err);
        if !err.is_null() {
            sqlite3_free(err.cast());
        }
        panic!("exec failed ({rc}): {msg:?} on {sql}");
    }
}

pub unsafe fn exec_res(db: *mut sqlite3, sql: &str) -> Result<(), String> {
    let csql = CString::new(sql).unwrap();
    let mut err: *mut c_char = null_mut();
    let rc = sqlite3_exec(db, csql.as_ptr(), None, null_mut(), &mut err);
    if rc == SQLITE_OK {
        Ok(())
    } else {
        let msg = cstr_opt(err);
        if !err.is_null() {
            sqlite3_free(err.cast());
        }
        let ext = sqlite3_extended_errcode(db);
        Err(norm_err(rc, ext, msg.as_deref()))
    }
}

pub unsafe fn query_strs(db: *mut sqlite3, sql: &str) -> Result<Vec<Vec<String>>, String> {
    let csql = CString::new(sql).unwrap();
    let mut stmt = null_mut();
    let rc = sqlite3_prepare_v2(db, csql.as_ptr(), -1, &mut stmt, null_mut());
    if rc != SQLITE_OK {
        return Err(db_err(db, rc));
    }
    let cols = sqlite3_column_count(stmt);
    let mut rows = Vec::new();
    loop {
        let s = sqlite3_step(stmt);
        if s == SQLITE_ROW {
            let mut row = Vec::with_capacity(cols as usize);
            for i in 0..cols {
                let ty = sqlite3_column_type(stmt, i);
                if ty == SQLITE_NULL {
                    row.push("NULL".to_string());
                } else if ty == SQLITE_BLOB {
                    let p = sqlite3_column_blob(stmt, i).cast::<u8>();
                    let n = sqlite3_column_bytes(stmt, i) as usize;
                    if p.is_null() || n == 0 {
                        row.push("x''".to_string());
                    } else {
                        row.push(format!("x'{}'", hex(std::slice::from_raw_parts(p, n))));
                    }
                } else {
                    let p = sqlite3_column_text(stmt, i);
                    let n = sqlite3_column_bytes(stmt, i) as usize;
                    if p.is_null() {
                        row.push("NULL".to_string());
                    } else {
                        let bytes = std::slice::from_raw_parts(p, n);
                        row.push(String::from_utf8_lossy(bytes).into_owned());
                    }
                }
            }
            rows.push(row);
        } else if s == SQLITE_DONE {
            break;
        } else {
            let e = db_err(db, s);
            sqlite3_finalize(stmt);
            return Err(e);
        }
    }
    let frc = sqlite3_finalize(stmt);
    if frc != SQLITE_OK {
        return Err(db_err(db, frc));
    }
    Ok(rows)
}

pub unsafe fn fmt_val(v: *mut sqlite3_value) -> String {
    if v.is_null() {
        return "NONE".to_string();
    }
    match sqlite3_value_type(v) {
        SQLITE_NULL => "NULL".to_string(),
        SQLITE_INTEGER => format!("I({})", sqlite3_value_int64(v)),
        SQLITE_FLOAT => format!("F({:?})", sqlite3_value_double(v)),
        SQLITE_TEXT => {
            let p = sqlite3_value_text(v);
            let n = sqlite3_value_bytes(v) as usize;
            let b = if p.is_null() { &[] } else { std::slice::from_raw_parts(p, n) };
            format!("T('{}')", String::from_utf8_lossy(b))
        }
        SQLITE_BLOB => {
            let p = sqlite3_value_blob(v).cast::<u8>();
            let n = sqlite3_value_bytes(v) as usize;
            let b = if p.is_null() || n == 0 { &[] } else { std::slice::from_raw_parts(p, n) };
            format!("B({})", hex(b))
        }
        t => format!("?({t})"),
    }
}

pub fn fmt_rows(r: Result<Vec<Vec<String>>, String>) -> String {
    match r {
        Ok(rows) => rows.into_iter().map(|r| r.join("|")).collect::<Vec<_>>().join(";"),
        Err(e) => e,
    }
}
