#![allow(dead_code)]
#![forbid(unsafe_code)]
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

pub fn fmt_rows(r: Result<Vec<Vec<String>>, String>) -> String {
    match r {
        Ok(rows) => rows
            .into_iter()
            .map(|r| r.join("|"))
            .collect::<Vec<_>>()
            .join(";"),
        Err(e) => e,
    }
}

pub fn alloc_cstr(l: &mut Library, s: &str) -> Handle<Text> {
    let cs = CString::new(s).unwrap();
    let b = cs.as_bytes_with_nul();
    let p = l.sqlite3_malloc64(b.len() as u64).unwrap();
    l.alloc_bytes(p, b.len()).copy_from_slice(b);
    p.cast::<Text>()
}

pub fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for byte in b {
        use std::fmt::Write;
        let _ = write!(s, "{byte:02x}");
    }
    s
}
