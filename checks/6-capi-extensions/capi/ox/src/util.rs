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

pub fn fmt_u16(u: &[u16]) -> String {
    let parts: Vec<String> = u.iter().map(|c| format!("{c:04x}")).collect();
    format!("[{}]", parts.join(","))
}

pub fn u16_to_ne_bytes(u: &[u16]) -> Vec<u8> {
    u.iter().flat_map(|c| c.to_ne_bytes()).collect()
}

pub fn str_to_u16_ne_bytes(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_ne_bytes).collect()
}

pub fn str_to_u16_units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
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

pub fn get_fts5_api(l: &mut Library, db: Handle<sqlite3>) -> Handle<fts5_api> {
    let place = l.sqlite3_malloc64(8).unwrap();
    l.alloc_bytes(place, 8).fill(0);
    let s = l
        .sqlite3_prepare_v2(db, Some(b"SELECT fts5(?1)"))
        .unwrap()
        .0
        .unwrap();
    l.sqlite3_bind_pointer(s, 1, Some(Box::new(place)), c"fts5_api_ptr")
        .unwrap();
    assert_eq!(l.sqlite3_step(s), Ok(Step::Row));
    assert_eq!(l.sqlite3_finalize(s), Ok(()));
    let api = l.handle_at::<fts5_api>(place.cast(), 0).expect("fts5_api");
    l.sqlite3_free(place);
    api
}

pub fn read_text_len(l: &Library, h: Handle<Text>, len: usize) -> Vec<u8> {
    let p = h.cast::<u8>();
    (0..len).map(|i| l.get::<u8>(p, i)).collect()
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
