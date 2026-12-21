use std::collections::HashSet;
use std::env;
use std::ffi::{CStr, CString};
use std::fs;
use std::io::Write;
use std::os::raw::{c_char, c_int, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::ptr;
use std::slice;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use ox_sqlite::{
    sqlite3, sqlite3_stmt, Datatype, Error as OxError, Handle, Library, OpenFlags, ResultCode, Step,
};

const MAX_SAVED_FINDINGS: usize = 50;
const MAX_TSV_FINDINGS: usize = 2000;
const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;
const GROUPS: [&str; 4] = ["select", "evidence", "index", "random"];

#[derive(Clone, Debug, PartialEq, Eq)]
struct DbError {
    ext_code: i32,
    message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum RawCell {
    Null,
    Int(i64),
    Float(u64),
    Text(Vec<u8>),
    Blob(Vec<u8>),
}

#[derive(Clone, Debug)]
struct QueryOutput {
    n_cols: usize,
    raw_rows: Vec<Vec<RawCell>>,
    slt_values: Vec<String>,
}

fn format_slt_text(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "(empty)".to_string();
    }
    let mut s = String::with_capacity(bytes.len());
    for &b in bytes {
        if (0x20..=0x7e).contains(&b) {
            s.push(b as char);
        } else {
            s.push('@');
        }
    }
    s
}

// ---------- RFC 1321 MD5 ----------

fn md5_hex(data: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee,
        0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be,
        0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa,
        0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c,
        0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05,
        0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039,
        0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1,
        0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];

    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, word) in m.iter_mut().enumerate() {
            let off = i * 4;
            *word = u32::from_le_bytes([
                chunk[off],
                chunk[off + 1],
                chunk[off + 2],
                chunk[off + 3],
            ]);
        }
        let mut a = a0;
        let mut b = b0;
        let mut c = c0;
        let mut d = d0;
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut digest = [0u8; 16];
    digest[0..4].copy_from_slice(&a0.to_le_bytes());
    digest[4..8].copy_from_slice(&b0.to_le_bytes());
    digest[8..12].copy_from_slice(&c0.to_le_bytes());
    digest[12..16].copy_from_slice(&d0.to_le_bytes());

    let mut out = String::with_capacity(32);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

// ---------- Original SQLite C backend ----------

mod orig {
    use super::*;

    #[repr(C)]
    struct CSqlite3 {
        _private: [u8; 0],
    }

    #[repr(C)]
    struct CSqlite3Stmt {
        _private: [u8; 0],
    }

    const SQLITE_OK: c_int = 0;
    const SQLITE_ROW: c_int = 100;
    const SQLITE_DONE: c_int = 101;
    const SQLITE_INTEGER: c_int = 1;
    const SQLITE_FLOAT: c_int = 2;
    const SQLITE_TEXT: c_int = 3;
    const SQLITE_BLOB: c_int = 4;
    const SQLITE_NULL: c_int = 5;
    const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;
    const SQLITE_OPEN_READWRITE: c_int = 0x0000_0002;
    const SQLITE_OPEN_CREATE: c_int = 0x0000_0004;

    extern "C" {
        fn sqlite3_open_v2(
            filename: *const c_char,
            pp_db: *mut *mut CSqlite3,
            flags: c_int,
            z_vfs: *const c_char,
        ) -> c_int;
        fn sqlite3_close_v2(db: *mut CSqlite3) -> c_int;
        fn sqlite3_prepare_v2(
            db: *mut CSqlite3,
            z_sql: *const c_char,
            n_byte: c_int,
            pp_stmt: *mut *mut CSqlite3Stmt,
            pz_tail: *mut *const c_char,
        ) -> c_int;
        fn sqlite3_step(stmt: *mut CSqlite3Stmt) -> c_int;
        fn sqlite3_finalize(stmt: *mut CSqlite3Stmt) -> c_int;
        fn sqlite3_column_count(stmt: *mut CSqlite3Stmt) -> c_int;
        fn sqlite3_column_type(stmt: *mut CSqlite3Stmt, i_col: c_int) -> c_int;
        fn sqlite3_column_int(stmt: *mut CSqlite3Stmt, i_col: c_int) -> c_int;
        fn sqlite3_column_int64(stmt: *mut CSqlite3Stmt, i_col: c_int) -> i64;
        fn sqlite3_column_double(stmt: *mut CSqlite3Stmt, i_col: c_int) -> f64;
        fn sqlite3_column_text(stmt: *mut CSqlite3Stmt, i_col: c_int) -> *const u8;
        fn sqlite3_column_blob(stmt: *mut CSqlite3Stmt, i_col: c_int) -> *const c_void;
        fn sqlite3_column_bytes(stmt: *mut CSqlite3Stmt, i_col: c_int) -> c_int;
        fn sqlite3_errmsg(db: *mut CSqlite3) -> *const c_char;
        fn sqlite3_extended_errcode(db: *mut CSqlite3) -> c_int;
        fn sqlite3_errstr(rc: c_int) -> *const c_char;
    }

    unsafe fn c_str_to_string(p: *const c_char) -> Option<String> {
        if p.is_null() {
            None
        } else {
            Some(CStr::from_ptr(p).to_string_lossy().into_owned())
        }
    }

    unsafe fn err_from_db(db: *mut CSqlite3, fallback_rc: c_int) -> DbError {
        let ext_code = if !db.is_null() {
            sqlite3_extended_errcode(db)
        } else {
            fallback_rc
        };
        let message = if !db.is_null() {
            c_str_to_string(sqlite3_errmsg(db))
        } else {
            None
        }
        .or_else(|| c_str_to_string(sqlite3_errstr(fallback_rc)))
        .unwrap_or_else(|| format!("error {fallback_rc}"));
        DbError { ext_code, message }
    }

    pub struct OrigEngine {
        db: *mut CSqlite3,
    }

    impl OrigEngine {
        pub fn open(path: &str, readonly: bool) -> Result<Self, DbError> {
            let cpath = CString::new(path).map_err(|_| DbError {
                ext_code: 1,
                message: "invalid NUL byte in database path".to_string(),
            })?;
            let flags = if readonly {
                SQLITE_OPEN_READONLY
            } else {
                SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE
            };
            let mut db: *mut CSqlite3 = ptr::null_mut();
            let rc = unsafe { sqlite3_open_v2(cpath.as_ptr(), &mut db, flags, ptr::null()) };
            if rc != SQLITE_OK {
                let err = unsafe { err_from_db(db, rc) };
                if !db.is_null() {
                    unsafe {
                        sqlite3_close_v2(db);
                    }
                }
                return Err(err);
            }
            let mut eng = Self { db };
            if !readonly {
                eng.exec_stmt("PRAGMA synchronous=OFF;")?;
            }
            Ok(eng)
        }

        fn prepare<'s>(
            &mut self,
            sql: &'s [u8],
        ) -> Result<(Option<*mut CSqlite3Stmt>, &'s [u8]), DbError> {
            if sql.is_empty() {
                return Ok((None, &[]));
            }
            let n_byte = c_int::try_from(sql.len()).map_err(|_| DbError {
                ext_code: 18,
                message: "SQL statement too large".to_string(),
            })?;
            let mut stmt: *mut CSqlite3Stmt = ptr::null_mut();
            let mut pz_tail: *const c_char = ptr::null();
            let rc = unsafe {
                sqlite3_prepare_v2(
                    self.db,
                    sql.as_ptr() as *const c_char,
                    n_byte,
                    &mut stmt,
                    &mut pz_tail,
                )
            };
            if rc != SQLITE_OK {
                let err = unsafe { err_from_db(self.db, rc) };
                if !stmt.is_null() {
                    unsafe {
                        sqlite3_finalize(stmt);
                    }
                }
                return Err(err);
            }
            let offset = if pz_tail.is_null() {
                sql.len()
            } else {
                let base = sql.as_ptr() as usize;
                let tail = pz_tail as usize;
                tail.saturating_sub(base).min(sql.len())
            };
            let rest = &sql[offset..];
            if stmt.is_null() {
                Ok((None, rest))
            } else {
                Ok((Some(stmt), rest))
            }
        }

        pub fn exec_stmt(&mut self, sql: &str) -> Result<(), DbError> {
            let mut rest = sql.as_bytes();
            while !rest.is_empty() && !rest.iter().all(|b| b.is_ascii_whitespace()) {
                let (stmt_opt, tail) = self.prepare(rest)?;
                if let Some(stmt) = stmt_opt {
                    let mut step_err = None;
                    loop {
                        let rc = unsafe { sqlite3_step(stmt) };
                        match rc {
                            SQLITE_ROW => {}
                            SQLITE_DONE => break,
                            _ => {
                                step_err = Some(unsafe { err_from_db(self.db, rc) });
                                break;
                            }
                        }
                    }
                    let fin_rc = unsafe { sqlite3_finalize(stmt) };
                    if let Some(e) = step_err {
                        return Err(e);
                    }
                    if fin_rc != SQLITE_OK {
                        return Err(unsafe { err_from_db(self.db, fin_rc) });
                    }
                }
                if tail.len() >= rest.len() {
                    break;
                }
                rest = tail;
            }
            Ok(())
        }

        pub fn exec_query(&mut self, sql: &str, col_types: &[u8]) -> Result<QueryOutput, DbError> {
            let mut rest = sql.as_bytes();
            let mut stmt_ptr = None;
            while !rest.is_empty() && !rest.iter().all(|b| b.is_ascii_whitespace()) {
                let (s, tail) = self.prepare(rest)?;
                if let Some(p) = s {
                    stmt_ptr = Some(p);
                    break;
                }
                if tail.len() >= rest.len() {
                    break;
                }
                rest = tail;
            }
            let Some(stmt) = stmt_ptr else {
                return Ok(QueryOutput {
                    n_cols: 0,
                    raw_rows: Vec::new(),
                    slt_values: Vec::new(),
                });
            };
            let n_cols = unsafe { sqlite3_column_count(stmt) }.max(0) as usize;
            let mut raw_rows = Vec::new();
            let mut slt_values = Vec::new();
            let mut step_err = None;

            loop {
                let rc = unsafe { sqlite3_step(stmt) };
                match rc {
                    SQLITE_ROW => {
                        let mut row = Vec::with_capacity(n_cols);
                        for i in 0..n_cols {
                            let ci = i as c_int;
                            let ty = unsafe { sqlite3_column_type(stmt, ci) };
                            let raw = match ty {
                                SQLITE_NULL => RawCell::Null,
                                SQLITE_INTEGER => {
                                    RawCell::Int(unsafe { sqlite3_column_int64(stmt, ci) })
                                }
                                SQLITE_FLOAT => RawCell::Float(
                                    unsafe { sqlite3_column_double(stmt, ci) }.to_bits(),
                                ),
                                SQLITE_TEXT | SQLITE_BLOB => unsafe {
                                    let p = sqlite3_column_blob(stmt, ci) as *const u8;
                                    let n = sqlite3_column_bytes(stmt, ci);
                                    let b = if p.is_null() || n <= 0 {
                                        Vec::new()
                                    } else {
                                        slice::from_raw_parts(p, n as usize).to_vec()
                                    };
                                    if ty == SQLITE_TEXT {
                                        RawCell::Text(b)
                                    } else {
                                        RawCell::Blob(b)
                                    }
                                },
                                _ => RawCell::Null,
                            };
                            row.push(raw);

                            if i < col_types.len() {
                                let formatted = if ty == SQLITE_NULL {
                                    "NULL".to_string()
                                } else {
                                    match col_types[i] {
                                        b'I' => format!("{}", unsafe { sqlite3_column_int(stmt, ci) }),
                                        b'R' => format!("{:.3}", unsafe {
                                            sqlite3_column_double(stmt, ci)
                                        }),
                                        b'T' => unsafe {
                                            let p = sqlite3_column_text(stmt, ci) as *const c_char;
                                            if p.is_null() {
                                                "(empty)".to_string()
                                            } else {
                                                format_slt_text(CStr::from_ptr(p).to_bytes())
                                            }
                                        },
                                        _ => unsafe {
                                            let p = sqlite3_column_text(stmt, ci) as *const c_char;
                                            if p.is_null() {
                                                String::new()
                                            } else {
                                                CStr::from_ptr(p).to_string_lossy().into_owned()
                                            }
                                        },
                                    }
                                };
                                slt_values.push(formatted);
                            }
                        }
                        raw_rows.push(row);
                    }
                    SQLITE_DONE => break,
                    _ => {
                        step_err = Some(unsafe { err_from_db(self.db, rc) });
                        break;
                    }
                }
            }
            let fin_rc = unsafe { sqlite3_finalize(stmt) };
            if let Some(e) = step_err {
                return Err(e);
            }
            if fin_rc != SQLITE_OK {
                return Err(unsafe { err_from_db(self.db, fin_rc) });
            }
            Ok(QueryOutput {
                n_cols,
                raw_rows,
                slt_values,
            })
        }

        pub fn integrity_check(&mut self) -> Result<Vec<String>, DbError> {
            let out = self.exec_query("PRAGMA integrity_check;", b"T")?;
            Ok(out.slt_values)
        }

        pub fn close(mut self) -> Result<(), DbError> {
            if self.db.is_null() {
                return Ok(());
            }
            let db = self.db;
            self.db = ptr::null_mut();
            let rc = unsafe { sqlite3_close_v2(db) };
            if rc != SQLITE_OK {
                return Err(DbError {
                    ext_code: rc,
                    message: unsafe {
                        c_str_to_string(sqlite3_errstr(rc))
                            .unwrap_or_else(|| format!("error {rc}"))
                    },
                });
            }
            Ok(())
        }
    }

    impl Drop for OrigEngine {
        fn drop(&mut self) {
            if !self.db.is_null() {
                unsafe {
                    sqlite3_close_v2(self.db);
                }
                self.db = ptr::null_mut();
            }
        }
    }
}

// ---------- ox-sqlite safe Rust backend ----------

mod ox {
    use super::*;

    fn map_err(lib: &mut Library<'static>, err: OxError) -> DbError {
        let message = err.message.unwrap_or_else(|| {
            lib.sqlite3_errstr(ResultCode(err.code))
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("error {}", err.code))
        });
        DbError {
            ext_code: err.extended_code,
            message,
        }
    }

    pub struct OxEngine {
        lib: Library<'static>,
        db: Option<Handle<sqlite3>>,
    }

    impl OxEngine {
        pub fn open(path: &str, readonly: bool) -> Result<Self, DbError> {
            let mut lib = Library::new();
            let flags = if readonly {
                OpenFlags::SQLITE_OPEN_READONLY
            } else {
                OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0)
            };
            let db = lib
                .sqlite3_open_v2(path, flags, None)
                .map_err(|e| map_err(&mut lib, e))?;
            let mut eng = Self { lib, db: Some(db) };
            if !readonly {
                eng.exec_stmt("PRAGMA synchronous=OFF;")?;
            }
            Ok(eng)
        }

        pub fn exec_stmt(&mut self, sql: &str) -> Result<(), DbError> {
            let db = self.db.expect("database is open");
            let mut rest = sql.as_bytes();
            while !rest.is_empty() && !rest.iter().all(|b| b.is_ascii_whitespace()) {
                let (stmt_opt, tail) = self
                    .lib
                    .sqlite3_prepare_v2(db, Some(rest))
                    .map_err(|e| map_err(&mut self.lib, e))?;
                if let Some(stmt) = stmt_opt {
                    let mut step_err = None;
                    loop {
                        match self.lib.sqlite3_step(stmt) {
                            Ok(Step::Row) => {}
                            Ok(Step::Done) => break,
                            Err(e) => {
                                step_err = Some(map_err(&mut self.lib, e));
                                break;
                            }
                        }
                    }
                    let fin_res = self
                        .lib
                        .sqlite3_finalize(stmt)
                        .map_err(|e| map_err(&mut self.lib, e));
                    if let Some(e) = step_err {
                        return Err(e);
                    }
                    fin_res?;
                }
                if tail.len() >= rest.len() {
                    break;
                }
                rest = tail;
            }
            Ok(())
        }

        pub fn exec_query(&mut self, sql: &str, col_types: &[u8]) -> Result<QueryOutput, DbError> {
            let db = self.db.expect("database is open");
            let mut rest = sql.as_bytes();
            let mut stmt_opt: Option<Handle<sqlite3_stmt>> = None;
            while !rest.is_empty() && !rest.iter().all(|b| b.is_ascii_whitespace()) {
                let (s, tail) = self
                    .lib
                    .sqlite3_prepare_v2(db, Some(rest))
                    .map_err(|e| map_err(&mut self.lib, e))?;
                if s.is_some() {
                    stmt_opt = s;
                    break;
                }
                if tail.len() >= rest.len() {
                    break;
                }
                rest = tail;
            }
            let Some(stmt) = stmt_opt else {
                return Ok(QueryOutput {
                    n_cols: 0,
                    raw_rows: Vec::new(),
                    slt_values: Vec::new(),
                });
            };
            let n_cols = self.lib.sqlite3_column_count(stmt).max(0) as usize;
            let mut raw_rows = Vec::new();
            let mut slt_values = Vec::new();
            let mut step_err = None;

            loop {
                match self.lib.sqlite3_step(stmt) {
                    Ok(Step::Row) => {
                        let mut row = Vec::with_capacity(n_cols);
                        for i in 0..n_cols {
                            let ci = i as i32;
                            let dt = self.lib.sqlite3_column_type(stmt, ci);
                            let raw = if dt == Datatype::SQLITE_NULL {
                                RawCell::Null
                            } else if dt == Datatype::SQLITE_INTEGER {
                                RawCell::Int(self.lib.sqlite3_column_int64(stmt, ci))
                            } else if dt == Datatype::SQLITE_FLOAT {
                                RawCell::Float(self.lib.sqlite3_column_double(stmt, ci).to_bits())
                            } else if dt == Datatype::SQLITE_TEXT {
                                let b = self
                                    .lib
                                    .sqlite3_column_blob(stmt, ci)
                                    .map(|s| s.to_vec())
                                    .unwrap_or_default();
                                RawCell::Text(b)
                            } else if dt == Datatype::SQLITE_BLOB {
                                let b = self
                                    .lib
                                    .sqlite3_column_blob(stmt, ci)
                                    .map(|s| s.to_vec())
                                    .unwrap_or_default();
                                RawCell::Blob(b)
                            } else {
                                RawCell::Null
                            };
                            row.push(raw);

                            if i < col_types.len() {
                                let formatted = if dt == Datatype::SQLITE_NULL {
                                    "NULL".to_string()
                                } else {
                                    match col_types[i] {
                                        b'I' => format!("{}", self.lib.sqlite3_column_int(stmt, ci)),
                                        b'R' => {
                                            format!("{:.3}", self.lib.sqlite3_column_double(stmt, ci))
                                        }
                                        b'T' => match self.lib.sqlite3_column_text(stmt, ci) {
                                            Some(s) => format_slt_text(s.to_bytes()),
                                            None => "(empty)".to_string(),
                                        },
                                        _ => self
                                            .lib
                                            .sqlite3_column_text(stmt, ci)
                                            .map(|s| s.to_string_lossy().into_owned())
                                            .unwrap_or_default(),
                                    }
                                };
                                slt_values.push(formatted);
                            }
                        }
                        raw_rows.push(row);
                    }
                    Ok(Step::Done) => break,
                    Err(e) => {
                        step_err = Some(map_err(&mut self.lib, e));
                        break;
                    }
                }
            }
            let fin_res = self
                .lib
                .sqlite3_finalize(stmt)
                .map_err(|e| map_err(&mut self.lib, e));
            if let Some(e) = step_err {
                return Err(e);
            }
            fin_res?;
            Ok(QueryOutput {
                n_cols,
                raw_rows,
                slt_values,
            })
        }

        pub fn integrity_check(&mut self) -> Result<Vec<String>, DbError> {
            let out = self.exec_query("PRAGMA integrity_check;", b"T")?;
            Ok(out.slt_values)
        }

        pub fn close(mut self) -> Result<(), DbError> {
            if let Some(db) = self.db.take() {
                self.lib
                    .sqlite3_close_v2(db)
                    .map_err(|e| map_err(&mut self.lib, e))?;
            }
            Ok(())
        }
    }

    impl Drop for OxEngine {
        fn drop(&mut self) {
            if !thread::panicking() {
                if let Some(db) = self.db.take() {
                    let _ = self.lib.sqlite3_close_v2(db);
                }
            }
        }
    }
}

// ---------- sqllogictest parser ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortMode {
    Nosort,
    Rowsort,
    Valuesort,
}

#[derive(Clone, Debug)]
enum Expected {
    None,
    Values(Vec<String>),
    Hash(usize, String),
}

#[derive(Clone, Debug)]
enum Record {
    Statement {
        line_no: usize,
        expect_ok: bool,
        sql: String,
    },
    Query {
        line_no: usize,
        col_types: Vec<u8>,
        sort_mode: SortMode,
        sql: String,
        expected: Expected,
    },
}

fn strip_comment(line: &str) -> &str {
    match line.find('#') {
        Some(pos) => &line[..pos],
        None => line,
    }
}

fn parse_hash_line(line: &str) -> Option<(usize, String)> {
    let parts: Vec<&str> = line.split_ascii_whitespace().collect();
    if parts.len() == 5
        && parts[1] == "values"
        && parts[2] == "hashing"
        && parts[3] == "to"
        && parts[4].len() == 32
        && parts[4].bytes().all(|b| b.is_ascii_hexdigit())
    {
        if let Ok(n) = parts[0].parse::<usize>() {
            return Some((n, parts[4].to_ascii_lowercase()));
        }
    }
    None
}

fn parse_slt(content: &str) -> (Vec<Record>, usize) {
    let lines: Vec<&str> = content
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let mut records = Vec::new();
    let mut parse_skips = 0usize;
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            i += 1;
            continue;
        }

        let mut skip = false;
        while i < lines.len() {
            let t = lines[i].trim();
            if t.starts_with('#') {
                i += 1;
                continue;
            }
            if t.is_empty() {
                break;
            }
            let toks: Vec<&str> = strip_comment(t).split_ascii_whitespace().collect();
            if toks.first() == Some(&"skipif") {
                if let Some(eng) = toks.get(1) {
                    if eng.eq_ignore_ascii_case("sqlite") {
                        skip = true;
                    }
                }
                i += 1;
            } else if toks.first() == Some(&"onlyif") {
                if let Some(eng) = toks.get(1) {
                    if !eng.eq_ignore_ascii_case("sqlite") {
                        skip = true;
                    }
                }
                i += 1;
            } else {
                break;
            }
        }

        if i >= lines.len() || lines[i].trim().is_empty() {
            continue;
        }

        let line_no = i + 1;
        let toks: Vec<&str> = strip_comment(lines[i]).split_ascii_whitespace().collect();
        i += 1;
        if toks.is_empty() {
            continue;
        }

        if skip {
            while i < lines.len() && !lines[i].trim().is_empty() {
                i += 1;
            }
            continue;
        }

        match toks[0] {
            "halt" => break,
            "hash-threshold" => {
                while i < lines.len() && !lines[i].trim().is_empty() {
                    i += 1;
                }
            }
            "statement" => {
                let expect_ok = toks.get(1) == Some(&"ok");
                let mut sql_lines = Vec::new();
                while i < lines.len() && !lines[i].trim().is_empty() {
                    sql_lines.push(lines[i]);
                    i += 1;
                }
                let sql = sql_lines.join("\n");
                records.push(Record::Statement {
                    line_no,
                    expect_ok,
                    sql,
                });
            }
            "query" if toks.len() >= 2 => {
                let col_types = toks[1].as_bytes().to_vec();
                let sort_mode = match toks.get(2).copied().unwrap_or("nosort") {
                    "rowsort" => SortMode::Rowsort,
                    "valuesort" => SortMode::Valuesort,
                    _ => SortMode::Nosort,
                };
                let mut sql_lines = Vec::new();
                let mut saw_sep = false;
                while i < lines.len() {
                    let l = lines[i];
                    if l.trim().is_empty() {
                        break;
                    }
                    if l.trim() == "----" {
                        saw_sep = true;
                        i += 1;
                        break;
                    }
                    sql_lines.push(l);
                    i += 1;
                }
                let expected = if saw_sep {
                    let mut exp_lines = Vec::new();
                    while i < lines.len() && !lines[i].trim().is_empty() {
                        exp_lines.push(lines[i].to_string());
                        i += 1;
                    }
                    if exp_lines.len() == 1 {
                        if let Some((n, h)) = parse_hash_line(&exp_lines[0]) {
                            Expected::Hash(n, h)
                        } else {
                            Expected::Values(exp_lines)
                        }
                    } else {
                        Expected::Values(exp_lines)
                    }
                } else {
                    Expected::None
                };
                records.push(Record::Query {
                    line_no,
                    col_types,
                    sort_mode,
                    sql: sql_lines.join("\n"),
                    expected,
                });
            }
            _ => {
                parse_skips += 1;
                while i < lines.len() && !lines[i].trim().is_empty() {
                    i += 1;
                }
            }
        }
    }

    (records, parse_skips)
}

fn sort_slt_values(vals: &[String], n_cols: usize, sort_mode: SortMode) -> Vec<String> {
    let mut out = vals.to_vec();
    match sort_mode {
        SortMode::Nosort => out,
        SortMode::Valuesort => {
            out.sort();
            out
        }
        SortMode::Rowsort => {
            if n_cols == 0 || out.len() % n_cols != 0 {
                return out;
            }
            let mut rows: Vec<Vec<String>> = out.chunks_exact(n_cols).map(|c| c.to_vec()).collect();
            rows.sort();
            let mut flat = Vec::with_capacity(out.len());
            for row in rows {
                flat.extend(row);
            }
            flat
        }
    }
}

fn matches_expected(vals: &[String], n_cols: usize, sort_mode: SortMode, exp: &Expected) -> bool {
    match exp {
        Expected::None => true,
        Expected::Values(expected_vals) => {
            let sorted = sort_slt_values(vals, n_cols, sort_mode);
            sorted == *expected_vals
        }
        Expected::Hash(expected_n, expected_hex) => {
            let sorted = sort_slt_values(vals, n_cols, sort_mode);
            if sorted.len() != *expected_n {
                return false;
            }
            let mut buf = String::new();
            for v in &sorted {
                buf.push_str(v);
                buf.push('\n');
            }
            md5_hex(buf.as_bytes()) == *expected_hex
        }
    }
}

// ---------- Finding logging & stats ----------

#[derive(Default, Clone)]
struct GroupStats {
    files_done: usize,
    files_total: usize,
    stmts: usize,
    queries: usize,
    same: usize,
    stmt_diff: usize,
    query_diff: usize,
    order_diff: usize,
    panic: usize,
    integrity_diff: usize,
    cross_diff: usize,
    orig_exp_fail: usize,
    ox_exp_fail: usize,
    parse_skips: usize,
}

struct FindingEvent {
    kind: &'static str,
    group: &'static str,
    rel_path: String,
    line_no: usize,
    sig: String,
    details: String,
    repro_sql: String,
}

struct SharedState {
    findings_dir: PathBuf,
    seen_sigs: HashSet<(String, String, String)>,
    saved_files: usize,
    tsv_rows: Vec<(String, String, String, usize, String)>,
    total_findings: usize,
    order_saved: usize,
    groups: [GroupStats; 4],
    done_files: usize,
}

fn group_idx(g: &str) -> usize {
    match g {
        "select" => 0,
        "evidence" => 1,
        "index" => 2,
        _ => 3,
    }
}

fn normalize_sig(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(120));
    let mut in_num = false;
    for ch in raw.chars() {
        if ch == '\n' || ch == '\r' || ch == '\t' {
            if !out.ends_with(' ') {
                out.push(' ');
            }
            in_num = false;
        } else if ch.is_ascii_digit() {
            if !in_num {
                out.push('N');
                in_num = true;
            }
        } else {
            out.push(ch);
            in_num = false;
        }
        if out.len() >= 120 {
            break;
        }
    }
    out
}

fn sanitize_stem(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(90));
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.' {
            out.push(ch);
        } else {
            out.push('_');
        }
        if out.len() >= 90 {
            break;
        }
    }
    out
}

fn record_finding(shared: &Mutex<SharedState>, ev: FindingEvent) {
    let mut st = shared.lock().unwrap();
    st.total_findings += 1;
    let norm = normalize_sig(&ev.sig);
    if st.tsv_rows.len() < MAX_TSV_FINDINGS {
        st.tsv_rows.push((
            ev.kind.to_string(),
            ev.group.to_string(),
            ev.rel_path.clone(),
            ev.line_no,
            norm.clone(),
        ));
    }
    let key = (ev.kind.to_string(), ev.group.to_string(), norm.clone());
    let should_save = if ev.kind == "ORDER_DIFF" {
        if st.order_saved < 5 && !st.seen_sigs.contains(&key) && st.saved_files < MAX_SAVED_FINDINGS {
            st.order_saved += 1;
            true
        } else {
            false
        }
    } else {
        !st.seen_sigs.contains(&key) && st.saved_files < MAX_SAVED_FINDINGS
    };
    if should_save {
        st.seen_sigs.insert(key);
        st.saved_files += 1;
        let idx = st.saved_files;
        let stem = sanitize_stem(&format!("{idx:02}_{}_{}_{}", ev.kind, ev.group, ev.rel_path));
        let log_path = st.findings_dir.join(format!("{stem}.log"));
        let sql_path = st.findings_dir.join(format!("{stem}.sql"));
        let log_body = format!(
            "kind={}\ngroup={}\nfile={}\nline={}\nsig={}\n{}\n",
            ev.kind, ev.group, ev.rel_path, ev.line_no, norm, ev.details
        );
        let _ = fs::write(&log_path, log_body);
        let _ = fs::write(&sql_path, &ev.repro_sql);
    }
}

fn build_repro(setup: &[String], trigger: &str) -> String {
    let mut buf = String::new();
    for s in setup {
        buf.push_str(s.trim_end());
        if !s.trim_end().ends_with(';') {
            buf.push(';');
        }
        buf.push('\n');
    }
    if !trigger.is_empty() {
        buf.push_str("-- TRIGGER:\n");
        buf.push_str(trigger.trim_end());
        if !trigger.trim_end().ends_with(';') {
            buf.push(';');
        }
        buf.push('\n');
    }
    buf
}

fn fmt_raw_preview(rows: &[Vec<RawCell>]) -> String {
    let mut out = String::new();
    for row in rows.iter().take(12) {
        out.push_str("  [");
        for (i, c) in row.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            match c {
                RawCell::Null => out.push_str("NULL"),
                RawCell::Int(v) => out.push_str(&format!("INT({v})")),
                RawCell::Float(bits) => out.push_str(&format!("FLT({})", f64::from_bits(*bits))),
                RawCell::Text(b) => {
                    let s = String::from_utf8_lossy(b);
                    let trunc: String = s.chars().take(40).collect();
                    out.push_str(&format!("TXT({trunc:?})"));
                }
                RawCell::Blob(b) => out.push_str(&format!("BLOB(len={})", b.len())),
            }
        }
        out.push_str("]\n");
    }
    if rows.len() > 12 {
        out.push_str(&format!("  ... ({} total rows)\n", rows.len()));
    }
    out
}

fn fmt_panic(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

fn remove_db_files(base: &Path) {
    let _ = fs::remove_file(base);
    let mut wal = base.as_os_str().to_os_string();
    wal.push("-wal");
    let _ = fs::remove_file(&wal);
    let mut shm = base.as_os_str().to_os_string();
    shm.push("-shm");
    let _ = fs::remove_file(&shm);
    let mut jrn = base.as_os_str().to_os_string();
    jrn.push("-journal");
    let _ = fs::remove_file(&jrn);
}

#[derive(Clone)]
struct TestEntry {
    group: &'static str,
    rel_path: String,
    full_path: PathBuf,
}

fn run_one_file(
    entry: &TestEntry,
    file_id: usize,
    work_dir: &Path,
    shared: &Mutex<SharedState>,
) -> GroupStats {
    let mut gs = GroupStats::default();
    gs.files_done = 1;

    let orig_db = work_dir.join(format!("orig_{file_id}.db"));
    let ox_db = work_dir.join(format!("ox_{file_id}.db"));
    remove_db_files(&orig_db);
    remove_db_files(&ox_db);

    let orig_db_str = orig_db.to_string_lossy().into_owned();
    let ox_db_str = ox_db.to_string_lossy().into_owned();

    let raw_bytes = match fs::read(&entry.full_path) {
        Ok(b) => b,
        Err(e) => {
            record_finding(
                shared,
                FindingEvent {
                    kind: "HARNESS_ERR",
                    group: entry.group,
                    rel_path: entry.rel_path.clone(),
                    line_no: 0,
                    sig: format!("read error: {e}"),
                    details: format!("failed to read {}: {e}", entry.full_path.display()),
                    repro_sql: String::new(),
                },
            );
            return gs;
        }
    };
    let text = String::from_utf8_lossy(&raw_bytes);
    let (records, parse_skips) = parse_slt(&text);
    gs.parse_skips = parse_skips;

    let mut orig_eng = match orig::OrigEngine::open(&orig_db_str, false) {
        Ok(e) => e,
        Err(e) => {
            record_finding(
                shared,
                FindingEvent {
                    kind: "HARNESS_ERR",
                    group: entry.group,
                    rel_path: entry.rel_path.clone(),
                    line_no: 0,
                    sig: format!("orig open failed: {}", e.ext_code),
                    details: format!("{e:?}"),
                    repro_sql: String::new(),
                },
            );
            remove_db_files(&orig_db);
            return gs;
        }
    };

    let ox_open_res = catch_unwind(AssertUnwindSafe(|| ox::OxEngine::open(&ox_db_str, false)));
    let mut ox_eng = match ox_open_res {
        Ok(Ok(e)) => e,
        Ok(Err(e)) => {
            gs.stmt_diff += 1;
            record_finding(
                shared,
                FindingEvent {
                    kind: "STMT_DIFF",
                    group: entry.group,
                    rel_path: entry.rel_path.clone(),
                    line_no: 0,
                    sig: format!("ox open failed: {} {}", e.ext_code, e.message),
                    details: format!("orig open: OK\nox open: Err({e:?})"),
                    repro_sql: String::new(),
                },
            );
            let _ = orig_eng.close();
            remove_db_files(&orig_db);
            remove_db_files(&ox_db);
            return gs;
        }
        Err(p) => {
            let msg = fmt_panic(p);
            gs.panic += 1;
            record_finding(
                shared,
                FindingEvent {
                    kind: "PANIC",
                    group: entry.group,
                    rel_path: entry.rel_path.clone(),
                    line_no: 0,
                    sig: format!("ox open panic: {msg}"),
                    details: format!("panic on ox open: {msg}"),
                    repro_sql: String::new(),
                },
            );
            let _ = orig_eng.close();
            remove_db_files(&orig_db);
            remove_db_files(&ox_db);
            return gs;
        }
    };

    let mut setup_sql: Vec<String> = Vec::new();
    let mut ox_panicked = false;

    for rec in records {
        match rec {
            Record::Statement {
                line_no,
                expect_ok,
                sql,
            } => {
                gs.stmts += 1;
                let orig_res = orig_eng.exec_stmt(&sql);
                let ox_call = catch_unwind(AssertUnwindSafe(|| ox_eng.exec_stmt(&sql)));
                let ox_res = match ox_call {
                    Ok(r) => r,
                    Err(p) => {
                        let msg = fmt_panic(p);
                        gs.panic += 1;
                        ox_panicked = true;
                        record_finding(
                            shared,
                            FindingEvent {
                                kind: "PANIC",
                                group: entry.group,
                                rel_path: entry.rel_path.clone(),
                                line_no,
                                sig: format!("stmt panic: {msg}"),
                                details: format!("orig={orig_res:?}\nox=PANIC({msg})\nSQL:\n{sql}"),
                                repro_sql: build_repro(&setup_sql, &sql),
                            },
                        );
                        break;
                    }
                };

                if orig_res.is_ok() != expect_ok {
                    gs.orig_exp_fail += 1;
                }
                if ox_res.is_ok() != expect_ok {
                    gs.ox_exp_fail += 1;
                }
                if orig_res == ox_res {
                    gs.same += 1;
                } else {
                    gs.stmt_diff += 1;
                    let sig = match (&orig_res, &ox_res) {
                        (Ok(()), Err(e)) => format!("orig=OK ox=ERR({}) {}", e.ext_code, e.message),
                        (Err(e), Ok(())) => format!("orig=ERR({}) ox=OK {}", e.ext_code, e.message),
                        (Err(a), Err(b)) => format!(
                            "orig=ERR({}:{}) ox=ERR({}:{})",
                            a.ext_code, a.message, b.ext_code, b.message
                        ),
                        _ => "stmt diff".to_string(),
                    };
                    record_finding(
                        shared,
                        FindingEvent {
                            kind: "STMT_DIFF",
                            group: entry.group,
                            rel_path: entry.rel_path.clone(),
                            line_no,
                            sig,
                            details: format!(
                                "expect_ok={expect_ok}\norig={orig_res:?}\nox={ox_res:?}\nSQL:\n{sql}"
                            ),
                            repro_sql: build_repro(&setup_sql, &sql),
                        },
                    );
                }
                if orig_res.is_ok() && ox_res.is_ok() {
                    setup_sql.push(sql);
                }
            }
            Record::Query {
                line_no,
                col_types,
                sort_mode,
                sql,
                expected,
            } => {
                gs.queries += 1;
                let orig_res = orig_eng.exec_query(&sql, &col_types);
                let ox_call = catch_unwind(AssertUnwindSafe(|| ox_eng.exec_query(&sql, &col_types)));
                let ox_res = match ox_call {
                    Ok(r) => r,
                    Err(p) => {
                        let msg = fmt_panic(p);
                        gs.panic += 1;
                        ox_panicked = true;
                        record_finding(
                            shared,
                            FindingEvent {
                                kind: "PANIC",
                                group: entry.group,
                                rel_path: entry.rel_path.clone(),
                                line_no,
                                sig: format!("query panic: {msg}"),
                                details: format!("ox=PANIC({msg})\nSQL:\n{sql}"),
                                repro_sql: build_repro(&setup_sql, &sql),
                            },
                        );
                        break;
                    }
                };

                match (&orig_res, &ox_res) {
                    (Ok(o), Ok(x)) => {
                        if !matches_expected(&o.slt_values, o.n_cols, sort_mode, &expected) {
                            gs.orig_exp_fail += 1;
                        }
                        if !matches_expected(&x.slt_values, x.n_cols, sort_mode, &expected) {
                            gs.ox_exp_fail += 1;
                        }
                        if o.n_cols == x.n_cols
                            && o.raw_rows == x.raw_rows
                            && o.slt_values == x.slt_values
                        {
                            gs.same += 1;
                        } else if o.n_cols != x.n_cols || o.raw_rows.len() != x.raw_rows.len() {
                            gs.query_diff += 1;
                            record_finding(
                                shared,
                                FindingEvent {
                                    kind: "QUERY_DIFF",
                                    group: entry.group,
                                    rel_path: entry.rel_path.clone(),
                                    line_no,
                                    sig: format!(
                                        "shape mismatch cols {}->{} rows {}->{}",
                                        o.n_cols,
                                        x.n_cols,
                                        o.raw_rows.len(),
                                        x.raw_rows.len()
                                    ),
                                    details: format!(
                                        "sort_mode={sort_mode:?}\nORIG:\n{}\nOX:\n{}\nSQL:\n{sql}",
                                        fmt_raw_preview(&o.raw_rows),
                                        fmt_raw_preview(&x.raw_rows)
                                    ),
                                    repro_sql: build_repro(&setup_sql, &sql),
                                },
                            );
                        } else if sort_mode != SortMode::Nosort {
                            let (o_raw_sorted, x_raw_sorted) = match sort_mode {
                                SortMode::Rowsort => {
                                    let mut a = o.raw_rows.clone();
                                    let mut b = x.raw_rows.clone();
                                    a.sort();
                                    b.sort();
                                    (a, b)
                                }
                                SortMode::Valuesort => {
                                    let mut a: Vec<RawCell> =
                                        o.raw_rows.iter().flatten().cloned().collect();
                                    let mut b: Vec<RawCell> =
                                        x.raw_rows.iter().flatten().cloned().collect();
                                    a.sort();
                                    b.sort();
                                    (vec![a], vec![b])
                                }
                                SortMode::Nosort => unreachable!(),
                            };
                            let o_slt_sorted = sort_slt_values(&o.slt_values, o.n_cols, sort_mode);
                            let x_slt_sorted = sort_slt_values(&x.slt_values, x.n_cols, sort_mode);
                            if o_raw_sorted == x_raw_sorted && o_slt_sorted == x_slt_sorted {
                                gs.order_diff += 1;
                                record_finding(
                                    shared,
                                    FindingEvent {
                                        kind: "ORDER_DIFF",
                                        group: entry.group,
                                        rel_path: entry.rel_path.clone(),
                                        line_no,
                                        sig: format!("order-only diff ({sort_mode:?})"),
                                        details: format!(
                                            "ORIG:\n{}\nOX:\n{}\nSQL:\n{sql}",
                                            fmt_raw_preview(&o.raw_rows),
                                            fmt_raw_preview(&x.raw_rows)
                                        ),
                                        repro_sql: build_repro(&setup_sql, &sql),
                                    },
                                );
                            } else {
                                gs.query_diff += 1;
                                record_finding(
                                    shared,
                                    FindingEvent {
                                        kind: "QUERY_DIFF",
                                        group: entry.group,
                                        rel_path: entry.rel_path.clone(),
                                        line_no,
                                        sig: format!("value mismatch ({sort_mode:?})"),
                                        details: format!(
                                            "ORIG sorted raw:\n{}\nOX sorted raw:\n{}\nSQL:\n{sql}",
                                            fmt_raw_preview(&o_raw_sorted),
                                            fmt_raw_preview(&x_raw_sorted)
                                        ),
                                        repro_sql: build_repro(&setup_sql, &sql),
                                    },
                                );
                            }
                        } else {
                            gs.query_diff += 1;
                            record_finding(
                                shared,
                                FindingEvent {
                                    kind: "QUERY_DIFF",
                                    group: entry.group,
                                    rel_path: entry.rel_path.clone(),
                                    line_no,
                                    sig: "value mismatch (Nosort)".to_string(),
                                    details: format!(
                                        "ORIG:\n{}\nOX:\n{}\nSQL:\n{sql}",
                                        fmt_raw_preview(&o.raw_rows),
                                        fmt_raw_preview(&x.raw_rows)
                                    ),
                                    repro_sql: build_repro(&setup_sql, &sql),
                                },
                            );
                        }
                    }
                    (Err(a), Err(b)) if a == b => {
                        gs.same += 1;
                    }
                    (o, x) => {
                        gs.query_diff += 1;
                        let sig = match (o, x) {
                            (Ok(_), Err(e)) => {
                                format!("query orig=OK ox=ERR({}) {}", e.ext_code, e.message)
                            }
                            (Err(e), Ok(_)) => {
                                format!("query orig=ERR({}) ox=OK {}", e.ext_code, e.message)
                            }
                            (Err(a), Err(b)) => format!(
                                "query orig=ERR({}:{}) ox=ERR({}:{})",
                                a.ext_code, a.message, b.ext_code, b.message
                            ),
                            _ => "query diff".to_string(),
                        };
                        record_finding(
                            shared,
                            FindingEvent {
                                kind: "QUERY_DIFF",
                                group: entry.group,
                                rel_path: entry.rel_path.clone(),
                                line_no,
                                sig,
                                details: format!(
                                    "orig={}\nox={}\nSQL:\n{sql}",
                                    match o {
                                        Ok(v) => format!("OK(rows={})", v.raw_rows.len()),
                                        Err(e) => format!("ERR({e:?})"),
                                    },
                                    match x {
                                        Ok(v) => format!("OK(rows={})", v.raw_rows.len()),
                                        Err(e) => format!("ERR({e:?})"),
                                    },
                                ),
                                repro_sql: build_repro(&setup_sql, &sql),
                            },
                        );
                    }
                }
            }
        }
    }

    if !ox_panicked {
        let ic_o = orig_eng.integrity_check();
        let ic_x = catch_unwind(AssertUnwindSafe(|| ox_eng.integrity_check()));
        match ic_x {
            Ok(ic_x_res) => {
                if ic_o != ic_x_res {
                    gs.integrity_diff += 1;
                    record_finding(
                        shared,
                        FindingEvent {
                            kind: "INTEGRITY_DIFF",
                            group: entry.group,
                            rel_path: entry.rel_path.clone(),
                            line_no: 0,
                            sig: format!("integrity orig={ic_o:?} ox={ic_x_res:?}"),
                            details: format!("orig={ic_o:?}\nox={ic_x_res:?}"),
                            repro_sql: build_repro(&setup_sql, "PRAGMA integrity_check;"),
                        },
                    );
                }
            }
            Err(p) => {
                let msg = fmt_panic(p);
                gs.panic += 1;
                ox_panicked = true;
                record_finding(
                    shared,
                    FindingEvent {
                        kind: "PANIC",
                        group: entry.group,
                        rel_path: entry.rel_path.clone(),
                        line_no: 0,
                        sig: format!("integrity_check panic: {msg}"),
                        details: format!("panic on ox integrity_check: {msg}"),
                        repro_sql: build_repro(&setup_sql, "PRAGMA integrity_check;"),
                    },
                );
            }
        }
    }

    let _ = orig_eng.close();
    if !ox_panicked {
        let _ = catch_unwind(AssertUnwindSafe(|| ox_eng.close()));
    } else {
        drop(ox_eng);
    }

    // Cross-check DB files on select* and evidence* suites
    if !ox_panicked && (entry.group == "select" || entry.group == "evidence") {
        let o_reads_x = orig::OrigEngine::open(&ox_db_str, true)
            .and_then(|mut e| {
                let r = e.integrity_check();
                let _ = e.close();
                r
            });
        let x_reads_o = catch_unwind(AssertUnwindSafe(|| {
            ox::OxEngine::open(&orig_db_str, true).and_then(|mut e| {
                let r = e.integrity_check();
                let _ = e.close();
                r
            })
        }));
        let ok_vec = vec!["ok".to_string()];
        let x_ok = match &x_reads_o {
            Ok(Ok(v)) => v == &ok_vec,
            _ => false,
        };
        let o_ok = match &o_reads_x {
            Ok(v) => v == &ok_vec,
            _ => false,
        };
        if !o_ok || !x_ok {
            gs.cross_diff += 1;
            record_finding(
                shared,
                FindingEvent {
                    kind: "CROSS_DIFF",
                    group: entry.group,
                    rel_path: entry.rel_path.clone(),
                    line_no: 0,
                    sig: format!("cross_check orig_reads_ox_ok={o_ok} ox_reads_orig_ok={x_ok}"),
                    details: format!(
                        "orig reads ox db: {o_reads_x:?}\nox reads orig db: {:?}",
                        match x_reads_o {
                            Ok(r) => format!("{r:?}"),
                            Err(p) => format!("PANIC({})", fmt_panic(p)),
                        }
                    ),
                    repro_sql: build_repro(&setup_sql, "PRAGMA integrity_check;"),
                },
            );
        }
    }

    remove_db_files(&orig_db);
    remove_db_files(&ox_db);
    gs
}

fn collect_tests(base: &Path, cur: &Path, out: &mut Vec<TestEntry>) {
    let Ok(rd) = fs::read_dir(cur) else {
        return;
    };
    for ent in rd.flatten() {
        let p = ent.path();
        if p.is_dir() {
            collect_tests(base, &p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("test") {
            let rel = p
                .strip_prefix(base)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            let group = if !rel.contains('/') {
                "select"
            } else if rel.starts_with("evidence/") {
                "evidence"
            } else if rel.starts_with("index/") {
                "index"
            } else if rel.starts_with("random/") {
                "random"
            } else {
                "random"
            };
            out.push(TestEntry {
                group,
                rel_path: rel,
                full_path: p,
            });
        }
    }
}

fn main() {
    assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(
        md5_hex(b"message digest"),
        "f96b697d7cb7938d525a2f31aaf161d0"
    );

    let args: Vec<String> = env::args().collect();
    let mut test_dir: Option<PathBuf> = None;
    let mut work_dir: Option<PathBuf> = None;
    let mut results_dir: Option<PathBuf> = None;
    let mut time_budget_secs: u64 = 9000;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--test-dir" => {
                i += 1;
                test_dir = args.get(i).map(PathBuf::from);
            }
            "--work-dir" => {
                i += 1;
                work_dir = args.get(i).map(PathBuf::from);
            }
            "--results-dir" => {
                i += 1;
                results_dir = args.get(i).map(PathBuf::from);
            }
            "--time-budget-secs" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    time_budget_secs = v.parse().expect("invalid --time-budget-secs");
                }
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }

    let test_dir = test_dir.expect("--test-dir required");
    let work_dir = work_dir.expect("--work-dir required");
    let results_dir = results_dir.expect("--results-dir required");
    let findings_dir = results_dir.join("findings");
    fs::create_dir_all(&work_dir).expect("create work dir");
    fs::create_dir_all(&findings_dir).expect("create findings dir");

    let mut tests = Vec::new();
    collect_tests(&test_dir, &test_dir, &mut tests);
    tests.sort_by(|a, b| (group_idx(a.group), &a.rel_path).cmp(&(group_idx(b.group), &b.rel_path)));
    let total_files = tests.len();
    if total_files == 0 {
        eprintln!("ERROR: no .test files found in {}", test_dir.display());
        std::process::exit(2);
    }

    let mut initial_groups: [GroupStats; 4] = Default::default();
    for t in &tests {
        initial_groups[group_idx(t.group)].files_total += 1;
    }

    let workers = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    println!(
        "slt-diff: discovered {total_files} .test files (select={}, evidence={}, index={}, random={}), workers={workers}, budget={time_budget_secs}s",
        initial_groups[0].files_total,
        initial_groups[1].files_total,
        initial_groups[2].files_total,
        initial_groups[3].files_total,
    );
    let _ = std::io::stdout().flush();

    let started = Instant::now();
    let budget = Duration::from_secs(time_budget_secs);
    let next_idx = AtomicUsize::new(0);
    let budget_stopped = AtomicBool::new(false);
    let shared = Mutex::new(SharedState {
        findings_dir,
        seen_sigs: HashSet::new(),
        saved_files: 0,
        tsv_rows: Vec::new(),
        total_findings: 0,
        order_saved: 0,
        groups: initial_groups,
        done_files: 0,
    });

    thread::scope(|scope| {
        for _ in 0..workers {
            let tests_ref = &tests;
            let next_ref = &next_idx;
            let stopped_ref = &budget_stopped;
            let shared_ref = &shared;
            let work_ref = &work_dir;
            thread::Builder::new()
                .stack_size(WORKER_STACK_BYTES)
                .spawn_scoped(scope, move || loop {
                    if started.elapsed() >= budget {
                        stopped_ref.store(true, Ordering::Relaxed);
                        break;
                    }
                    let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                    if idx >= tests_ref.len() {
                        break;
                    }
                    let entry = &tests_ref[idx];
                    let gs = run_one_file(entry, idx, work_ref, shared_ref);
                    let mut st = shared_ref.lock().unwrap();
                    let gi = group_idx(entry.group);
                    let g = &mut st.groups[gi];
                    g.files_done += gs.files_done;
                    g.stmts += gs.stmts;
                    g.queries += gs.queries;
                    g.same += gs.same;
                    g.stmt_diff += gs.stmt_diff;
                    g.query_diff += gs.query_diff;
                    g.order_diff += gs.order_diff;
                    g.panic += gs.panic;
                    g.integrity_diff += gs.integrity_diff;
                    g.cross_diff += gs.cross_diff;
                    g.orig_exp_fail += gs.orig_exp_fail;
                    g.ox_exp_fail += gs.ox_exp_fail;
                    g.parse_skips += gs.parse_skips;
                    st.done_files += 1;
                    let done = st.done_files;
                    if entry.group == "select"
                        || entry.group == "evidence"
                        || done % 25 == 0
                        || done == total_files
                    {
                        let diffs: usize = st
                            .groups
                            .iter()
                            .map(|x| x.stmt_diff + x.query_diff + x.integrity_diff + x.cross_diff)
                            .sum();
                        let panics: usize = st.groups.iter().map(|x| x.panic).sum();
                        println!(
                            "[{done}/{total_files}] group={} file={} stmts={} queries={} diffs={} panics={} elapsed={:.1}s",
                            entry.group,
                            entry.rel_path,
                            gs.stmts,
                            gs.queries,
                            diffs,
                            panics,
                            started.elapsed().as_secs_f64()
                        );
                        let _ = std::io::stdout().flush();
                    }
                })
                .expect("spawn worker thread");
        }
    });

    let elapsed_secs = started.elapsed().as_secs_f64();
    let stopped = budget_stopped.load(Ordering::Relaxed);
    let st = shared.lock().unwrap();

    let mut per_group_tsv = String::from(
        "group\tfiles_done\tfiles_total\tstmts\tqueries\tsame\tstmt_diff\tquery_diff\torder_diff\tpanic\tintegrity_diff\tcross_diff\torig_exp_fail\tox_exp_fail\n",
    );
    let mut tot = GroupStats::default();
    let mut summary = String::new();
    for (gi, gname) in GROUPS.iter().enumerate() {
        let g = &st.groups[gi];
        per_group_tsv.push_str(&format!(
            "{gname}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            g.files_done,
            g.files_total,
            g.stmts,
            g.queries,
            g.same,
            g.stmt_diff,
            g.query_diff,
            g.order_diff,
            g.panic,
            g.integrity_diff,
            g.cross_diff,
            g.orig_exp_fail,
            g.ox_exp_fail
        ));
        summary.push_str(&format!(
            "{gname}: files={}/{} stmts={} queries={} same={} stmt_diff={} query_diff={} order_diff={} panic={} integrity_diff={} cross_diff={} orig_exp_fail={} ox_exp_fail={} parse_skips={}\n",
            g.files_done,
            g.files_total,
            g.stmts,
            g.queries,
            g.same,
            g.stmt_diff,
            g.query_diff,
            g.order_diff,
            g.panic,
            g.integrity_diff,
            g.cross_diff,
            g.orig_exp_fail,
            g.ox_exp_fail,
            g.parse_skips
        ));
        tot.files_done += g.files_done;
        tot.files_total += g.files_total;
        tot.stmts += g.stmts;
        tot.queries += g.queries;
        tot.same += g.same;
        tot.stmt_diff += g.stmt_diff;
        tot.query_diff += g.query_diff;
        tot.order_diff += g.order_diff;
        tot.panic += g.panic;
        tot.integrity_diff += g.integrity_diff;
        tot.cross_diff += g.cross_diff;
        tot.orig_exp_fail += g.orig_exp_fail;
        tot.ox_exp_fail += g.ox_exp_fail;
        tot.parse_skips += g.parse_skips;
    }
    summary.push_str(&format!(
        "TOTAL: files={}/{} stmts={} queries={} same={} stmt_diff={} query_diff={} order_diff={} panic={} integrity_diff={} cross_diff={} orig_exp_fail={} ox_exp_fail={} parse_skips={}\n",
        tot.files_done,
        tot.files_total,
        tot.stmts,
        tot.queries,
        tot.same,
        tot.stmt_diff,
        tot.query_diff,
        tot.order_diff,
        tot.panic,
        tot.integrity_diff,
        tot.cross_diff,
        tot.orig_exp_fail,
        tot.ox_exp_fail,
        tot.parse_skips
    ));
    summary.push_str(&format!(
        "distinct_saved_findings={} total_findings={} elapsed_secs={:.1} budget_stopped={stopped}\n",
        st.saved_files, st.total_findings, elapsed_secs
    ));

    let mut findings_tsv = String::from("kind\tgroup\tfile\tline\tsignature\n");
    for (kind, group, file, line, sig) in &st.tsv_rows {
        findings_tsv.push_str(&format!("{kind}\t{group}\t{file}\t{line}\t{sig}\n"));
    }

    fs::write(results_dir.join("per_group.tsv"), per_group_tsv).expect("write per_group.tsv");
    fs::write(results_dir.join("findings.tsv"), findings_tsv).expect("write findings.tsv");
    fs::write(results_dir.join("summary.txt"), &summary).expect("write summary.txt");
    print!("{summary}");
}
