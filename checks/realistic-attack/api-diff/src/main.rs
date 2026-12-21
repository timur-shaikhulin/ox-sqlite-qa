use std::env;
use std::ffi::{CStr, CString};
use std::fs;
use std::os::raw::{c_char, c_int, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::ptr;
use std::slice;
use std::sync::{Arc, Mutex};
use std::thread;

use ox_sqlite::{
    sqlite3, sqlite3_context, sqlite3_value, Datatype, DeserializeFlags,
    Error as OxError, FunctionFlags, Handle, Library, OpenFlags, ResultCode, SerializeFlags, Step,
    TextEncoding, TraceEvent, TraceFlags, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_OMIT,
    SQLITE_CHANGESET_REPLACE, SQLITE_DELETE, SQLITE_DENY, SQLITE_IGNORE, SQLITE_OK, SQLITE_READ,
};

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
const SQLITE_UTF8_C: c_int = 1;
const SQLITE_UTF16_C: c_int = 4;
const SQLITE_DETERMINISTIC_C: c_int = 2048;
const SQLITE_TRACE_STMT_C: u32 = 1;
const SQLITE_DESERIALIZE_FREEONCLOSE_C: u32 = 1;
const SQLITE_DESERIALIZE_RESIZEABLE_C: u32 = 2;
const SQLITE_DESERIALIZE_READONLY_C: u32 = 4;

#[repr(C)]
struct CSqlite3 {
    _p: [u8; 0],
}
#[repr(C)]
struct CSqlite3Stmt {
    _p: [u8; 0],
}
#[repr(C)]
struct CSqlite3Blob {
    _p: [u8; 0],
}
#[repr(C)]
struct CSqlite3Context {
    _p: [u8; 0],
}
#[repr(C)]
struct CSqlite3Value {
    _p: [u8; 0],
}
#[repr(C)]
struct CSqlite3Session {
    _p: [u8; 0],
}
#[repr(C)]
struct CSqlite3Changegroup {
    _p: [u8; 0],
}
#[repr(C)]
struct CSqlite3ChangesetIter {
    _p: [u8; 0],
}

extern "C" {
    fn sqlite3_open_v2(f: *const c_char, db: *mut *mut CSqlite3, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_open16(f: *const c_void, db: *mut *mut CSqlite3) -> c_int;
    fn sqlite3_close_v2(db: *mut CSqlite3) -> c_int;
    fn sqlite3_complete16(sql: *const c_void) -> c_int;
    fn sqlite3_prepare_v2(db: *mut CSqlite3, sql: *const c_char, n: c_int, stmt: *mut *mut CSqlite3Stmt, tail: *mut *const c_char) -> c_int;
    fn sqlite3_prepare16_v2(db: *mut CSqlite3, sql: *const c_void, n: c_int, stmt: *mut *mut CSqlite3Stmt, tail: *mut *const c_void) -> c_int;
    fn sqlite3_step(stmt: *mut CSqlite3Stmt) -> c_int;
    fn sqlite3_reset(stmt: *mut CSqlite3Stmt) -> c_int;
    fn sqlite3_finalize(stmt: *mut CSqlite3Stmt) -> c_int;
    fn sqlite3_column_count(stmt: *mut CSqlite3Stmt) -> c_int;
    fn sqlite3_column_type(stmt: *mut CSqlite3Stmt, col: c_int) -> c_int;
    fn sqlite3_column_int64(stmt: *mut CSqlite3Stmt, col: c_int) -> i64;
    fn sqlite3_column_double(stmt: *mut CSqlite3Stmt, col: c_int) -> f64;
    fn sqlite3_column_text(stmt: *mut CSqlite3Stmt, col: c_int) -> *const u8;
    fn sqlite3_column_text16(stmt: *mut CSqlite3Stmt, col: c_int) -> *const u16;
    fn sqlite3_column_blob(stmt: *mut CSqlite3Stmt, col: c_int) -> *const c_void;
    fn sqlite3_column_bytes(stmt: *mut CSqlite3Stmt, col: c_int) -> c_int;
    fn sqlite3_column_bytes16(stmt: *mut CSqlite3Stmt, col: c_int) -> c_int;
    fn sqlite3_bind_blob(stmt: *mut CSqlite3Stmt, idx: c_int, p: *const c_void, n: c_int, dtor: isize) -> c_int;
    fn sqlite3_bind_text(stmt: *mut CSqlite3Stmt, idx: c_int, p: *const c_char, n: c_int, dtor: isize) -> c_int;
    fn sqlite3_bind_text16(stmt: *mut CSqlite3Stmt, idx: c_int, p: *const c_void, n: c_int, dtor: isize) -> c_int;
    fn sqlite3_bind_int64(stmt: *mut CSqlite3Stmt, idx: c_int, v: i64) -> c_int;
    fn sqlite3_bind_double(stmt: *mut CSqlite3Stmt, idx: c_int, v: f64) -> c_int;
    fn sqlite3_bind_null(stmt: *mut CSqlite3Stmt, idx: c_int) -> c_int;
    fn sqlite3_errmsg(db: *mut CSqlite3) -> *const c_char;
    fn sqlite3_errmsg16(db: *mut CSqlite3) -> *const u16;
    fn sqlite3_extended_errcode(db: *mut CSqlite3) -> c_int;
    fn sqlite3_expanded_sql(stmt: *mut CSqlite3Stmt) -> *mut c_char;
    fn sqlite3_normalized_sql(stmt: *mut CSqlite3Stmt) -> *const c_char;
    fn sqlite3_free(p: *mut c_void);
    fn sqlite3_malloc64(n: u64) -> *mut c_void;
    fn sqlite3_hard_heap_limit64(n: i64) -> i64;
    fn sqlite3_serialize(db: *mut CSqlite3, schema: *const c_char, sz: *mut i64, flags: u32) -> *mut u8;
    fn sqlite3_deserialize(db: *mut CSqlite3, schema: *const c_char, data: *mut u8, sz_db: i64, sz_buf: i64, flags: u32) -> c_int;
    fn sqlite3_blob_open(db: *mut CSqlite3, zdb: *const c_char, ztbl: *const c_char, zcol: *const c_char, row: i64, wr: c_int, out: *mut *mut CSqlite3Blob) -> c_int;
    fn sqlite3_blob_bytes(b: *mut CSqlite3Blob) -> c_int;
    fn sqlite3_blob_read(b: *mut CSqlite3Blob, z: *mut c_void, n: c_int, off: c_int) -> c_int;
    fn sqlite3_blob_write(b: *mut CSqlite3Blob, z: *const c_void, n: c_int, off: c_int) -> c_int;
    fn sqlite3_blob_reopen(b: *mut CSqlite3Blob, row: i64) -> c_int;
    fn sqlite3_blob_close(b: *mut CSqlite3Blob) -> c_int;
    fn sqlite3_create_collation_v2(
        db: *mut CSqlite3,
        name: *const c_char,
        enc: c_int,
        arg: *mut c_void,
        cmp: Option<extern "C" fn(*mut c_void, c_int, *const c_void, c_int, *const c_void) -> c_int>,
        destroy: Option<extern "C" fn(*mut c_void)>,
    ) -> c_int;
    fn sqlite3_create_collation16(
        db: *mut CSqlite3,
        name: *const c_void,
        enc: c_int,
        arg: *mut c_void,
        cmp: Option<extern "C" fn(*mut c_void, c_int, *const c_void, c_int, *const c_void) -> c_int>,
    ) -> c_int;
    fn sqlite3_create_function_v2(
        db: *mut CSqlite3,
        name: *const c_char,
        narg: c_int,
        enc: c_int,
        arg: *mut c_void,
        xfunc: Option<extern "C" fn(*mut CSqlite3Context, c_int, *mut *mut CSqlite3Value)>,
        xstep: Option<extern "C" fn(*mut CSqlite3Context, c_int, *mut *mut CSqlite3Value)>,
        xfinal: Option<extern "C" fn(*mut CSqlite3Context)>,
        destroy: Option<extern "C" fn(*mut c_void)>,
    ) -> c_int;
    fn sqlite3_create_function16(
        db: *mut CSqlite3,
        name: *const c_void,
        narg: c_int,
        enc: c_int,
        arg: *mut c_void,
        xfunc: Option<extern "C" fn(*mut CSqlite3Context, c_int, *mut *mut CSqlite3Value)>,
        xstep: Option<extern "C" fn(*mut CSqlite3Context, c_int, *mut *mut CSqlite3Value)>,
        xfinal: Option<extern "C" fn(*mut CSqlite3Context)>,
    ) -> c_int;
    fn sqlite3_create_window_function(
        db: *mut CSqlite3,
        name: *const c_char,
        narg: c_int,
        enc: c_int,
        arg: *mut c_void,
        xstep: Option<extern "C" fn(*mut CSqlite3Context, c_int, *mut *mut CSqlite3Value)>,
        xfinal: Option<extern "C" fn(*mut CSqlite3Context)>,
        xvalue: Option<extern "C" fn(*mut CSqlite3Context)>,
        xinverse: Option<extern "C" fn(*mut CSqlite3Context, c_int, *mut *mut CSqlite3Value)>,
        destroy: Option<extern "C" fn(*mut c_void)>,
    ) -> c_int;
    fn sqlite3_aggregate_context(ctx: *mut CSqlite3Context, n: c_int) -> *mut c_void;
    fn sqlite3_value_int64(v: *mut CSqlite3Value) -> i64;
    fn sqlite3_value_text(v: *mut CSqlite3Value) -> *const u8;
    fn sqlite3_value_bytes(v: *mut CSqlite3Value) -> c_int;
    fn sqlite3_result_int64(ctx: *mut CSqlite3Context, v: i64);
    fn sqlite3_result_double(ctx: *mut CSqlite3Context, v: f64);
    fn sqlite3_result_text(ctx: *mut CSqlite3Context, s: *const c_char, n: c_int, dtor: isize);
    fn sqlite3_result_blob(ctx: *mut CSqlite3Context, p: *const c_void, n: c_int, dtor: isize);
    fn sqlite3_result_null(ctx: *mut CSqlite3Context);
    fn sqlite3_result_error(ctx: *mut CSqlite3Context, s: *const c_char, n: c_int);
    fn sqlite3_result_error_code(ctx: *mut CSqlite3Context, code: c_int);
    fn sqlite3_set_authorizer(
        db: *mut CSqlite3,
        xauth: Option<extern "C" fn(*mut c_void, c_int, *const c_char, *const c_char, *const c_char, *const c_char) -> c_int>,
        arg: *mut c_void,
    ) -> c_int;
    fn sqlite3_commit_hook(db: *mut CSqlite3, cb: Option<extern "C" fn(*mut c_void) -> c_int>, arg: *mut c_void) -> *mut c_void;
    fn sqlite3_rollback_hook(db: *mut CSqlite3, cb: Option<extern "C" fn(*mut c_void)>, arg: *mut c_void) -> *mut c_void;
    fn sqlite3_update_hook(db: *mut CSqlite3, cb: Option<extern "C" fn(*mut c_void, c_int, *const c_char, *const c_char, i64)>, arg: *mut c_void) -> *mut c_void;
    fn sqlite3_preupdate_hook(db: *mut CSqlite3, cb: Option<extern "C" fn(*mut c_void, *mut CSqlite3, c_int, *const c_char, *const c_char, i64, i64)>, arg: *mut c_void) -> *mut c_void;
    fn sqlite3_preupdate_count(db: *mut CSqlite3) -> c_int;
    fn sqlite3_preupdate_depth(db: *mut CSqlite3) -> c_int;
    fn sqlite3_preupdate_new(db: *mut CSqlite3, idx: c_int, out: *mut *mut CSqlite3Value) -> c_int;
    fn sqlite3_preupdate_old(db: *mut CSqlite3, idx: c_int, out: *mut *mut CSqlite3Value) -> c_int;
    fn sqlite3_progress_handler(db: *mut CSqlite3, nops: c_int, cb: Option<extern "C" fn(*mut c_void) -> c_int>, arg: *mut c_void);
    fn sqlite3_trace_v2(db: *mut CSqlite3, mask: u32, cb: Option<extern "C" fn(u32, *mut c_void, *mut c_void, *mut c_void) -> c_int>, arg: *mut c_void) -> c_int;
    fn sqlite3_wal_hook(db: *mut CSqlite3, cb: Option<extern "C" fn(*mut c_void, *mut CSqlite3, *const c_char, c_int) -> c_int>, arg: *mut c_void) -> *mut c_void;
    fn sqlite3session_create(db: *mut CSqlite3, zdb: *const c_char, out: *mut *mut CSqlite3Session) -> c_int;
    fn sqlite3session_attach(s: *mut CSqlite3Session, ztbl: *const c_char) -> c_int;
    fn sqlite3session_changeset(s: *mut CSqlite3Session, sz: *mut c_int, out: *mut *mut c_void) -> c_int;
    fn sqlite3session_patchset(s: *mut CSqlite3Session, sz: *mut c_int, out: *mut *mut c_void) -> c_int;
    fn sqlite3session_delete(s: *mut CSqlite3Session);
    fn sqlite3changeset_invert(nin: c_int, pin: *const c_void, nout: *mut c_int, pout: *mut *mut c_void) -> c_int;
    fn sqlite3changegroup_new(out: *mut *mut CSqlite3Changegroup) -> c_int;
    fn sqlite3changegroup_add(g: *mut CSqlite3Changegroup, n: c_int, p: *mut c_void) -> c_int;
    fn sqlite3changegroup_output(g: *mut CSqlite3Changegroup, n: *mut c_int, p: *mut *mut c_void) -> c_int;
    fn sqlite3changegroup_delete(g: *mut CSqlite3Changegroup);
    fn sqlite3changeset_apply(
        db: *mut CSqlite3,
        n: c_int,
        p: *mut c_void,
        xfilter: Option<extern "C" fn(*mut c_void, *const c_char) -> c_int>,
        xconflict: Option<extern "C" fn(*mut c_void, c_int, *mut CSqlite3ChangesetIter) -> c_int>,
        arg: *mut c_void,
    ) -> c_int;
}

const SQLITE_TRANSIENT: isize = -1;

struct Reporter {
    results_dir: PathBuf,
    tsv: String,
    pass: usize,
    diff: usize,
    panic_cnt: usize,
    saved: usize,
}

impl Reporter {
    fn new(results_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(results_dir.join("findings"));
        Self {
            results_dir,
            tsv: String::from("suite\tcase\tverdict\torig\tox\n"),
            pass: 0,
            diff: 0,
            panic_cnt: 0,
            saved: 0,
        }
    }

    fn record(&mut self, suite: &str, case: &str, verdict: &str, orig: &str, ox: &str, detail: &str) {
        match verdict {
            "SAME" => self.pass += 1,
            "PANIC" => self.panic_cnt += 1,
            _ => self.diff += 1,
        }
        let o1 = orig.replace(['\t', '\n', '\r'], " ");
        let x1 = ox.replace(['\t', '\n', '\r'], " ");
        self.tsv.push_str(&format!("{suite}\t{case}\t{verdict}\t{o1}\t{x1}\n"));
        if verdict != "SAME" && self.saved < 50 {
            self.saved += 1;
            let stem = format!("api_{:02}_{}_{}_{}", self.saved, verdict, suite, case)
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                .collect::<String>();
            let body = format!("suite={suite}\ncase={case}\nverdict={verdict}\norig={orig}\nox={ox}\n{detail}\n");
            let _ = fs::write(self.results_dir.join("findings").join(format!("{stem}.log")), body);
        }
    }

    fn check_eq<T: PartialEq + std::fmt::Debug>(&mut self, suite: &str, case: &str, orig: T, ox: Result<T, String>) {
        match ox {
            Ok(x) if orig == x => {
                self.record(suite, case, "SAME", &format!("{orig:?}"), &format!("{x:?}"), "");
            }
            Ok(x) => {
                self.record(suite, case, "DIFF", &format!("{orig:?}"), &format!("{x:?}"), "");
            }
            Err(p) => {
                self.record(suite, case, "PANIC", &format!("{orig:?}"), &p, "");
            }
        }
    }

    fn flush(&self) {
        let _ = fs::write(self.results_dir.join("api_diff.tsv"), &self.tsv);
    }
}

fn fmt_panic(p: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic".to_string()
    }
}

fn c_exec(db: *mut CSqlite3, sql: &str) -> Result<Vec<String>, (i32, String)> {
    let mut rest = sql.as_bytes();
    let mut out = Vec::new();
    while !rest.is_empty() && !rest.iter().all(|b| b.is_ascii_whitespace()) {
        let mut stmt: *mut CSqlite3Stmt = ptr::null_mut();
        let mut tail: *const c_char = ptr::null();
        let rc = unsafe { sqlite3_prepare_v2(db, rest.as_ptr() as *const c_char, rest.len() as c_int, &mut stmt, &mut tail) };
        if rc != SQLITE_OK {
            let msg = unsafe { CStr::from_ptr(sqlite3_errmsg(db)).to_string_lossy().into_owned() };
            let ext = unsafe { sqlite3_extended_errcode(db) };
            if !stmt.is_null() {
                unsafe { sqlite3_finalize(stmt); }
            }
            return Err((ext, msg));
        }
        if !stmt.is_null() {
            let nc = unsafe { sqlite3_column_count(stmt) }.max(0) as usize;
            let mut err = None;
            loop {
                let s = unsafe { sqlite3_step(stmt) };
                match s {
                    SQLITE_ROW => {
                        let mut row = String::new();
                        for i in 0..nc {
                            if i > 0 { row.push('|'); }
                            let ty = unsafe { sqlite3_column_type(stmt, i as c_int) };
                            if ty == SQLITE_NULL {
                                row.push_str("NULL");
                            } else if ty == SQLITE_BLOB {
                                let p = unsafe { sqlite3_column_blob(stmt, i as c_int) } as *const u8;
                                let n = unsafe { sqlite3_column_bytes(stmt, i as c_int) }.max(0) as usize;
                                row.push_str(&format!("BLOB({})", n));
                                if !p.is_null() && n > 0 && n <= 16 {
                                    let b = unsafe { slice::from_raw_parts(p, n) };
                                    for byte in b { row.push_str(&format!("{byte:02x}")); }
                                }
                            } else {
                                let p = unsafe { sqlite3_column_text(stmt, i as c_int) };
                                let n = unsafe { sqlite3_column_bytes(stmt, i as c_int) }.max(0) as usize;
                                if !p.is_null() && n > 0 {
                                    let b = unsafe { slice::from_raw_parts(p, n) };
                                    row.push_str(&String::from_utf8_lossy(b));
                                }
                            }
                        }
                        out.push(row);
                    }
                    SQLITE_DONE => break,
                    _ => {
                        let msg = unsafe { CStr::from_ptr(sqlite3_errmsg(db)).to_string_lossy().into_owned() };
                        let ext = unsafe { sqlite3_extended_errcode(db) };
                        err = Some((ext, msg));
                        break;
                    }
                }
            }
            let frc = unsafe { sqlite3_finalize(stmt) };
            if let Some(e) = err { return Err(e); }
            if frc != SQLITE_OK {
                let msg = unsafe { CStr::from_ptr(sqlite3_errmsg(db)).to_string_lossy().into_owned() };
                let ext = unsafe { sqlite3_extended_errcode(db) };
                return Err((ext, msg));
            }
        }
        let off = if tail.is_null() { rest.len() } else { (tail as usize).saturating_sub(rest.as_ptr() as usize).min(rest.len()) };
        if off == 0 { break; }
        rest = &rest[off..];
    }
    Ok(out)
}

fn ox_exec(lib: &mut Library<'static>, db: Handle<sqlite3>, sql: &str) -> Result<Vec<String>, (i32, String)> {
    let mut rest = sql.as_bytes();
    let mut out = Vec::new();
    while !rest.is_empty() && !rest.iter().all(|b| b.is_ascii_whitespace()) {
        let (stmt_opt, tail) = lib.sqlite3_prepare_v2(db, Some(rest)).map_err(|e| {
            let m = e.message.unwrap_or_else(|| lib.sqlite3_errstr(ResultCode(e.code)).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
            (e.extended_code, m)
        })?;
        if let Some(stmt) = stmt_opt {
            let nc = lib.sqlite3_column_count(stmt).max(0) as usize;
            let mut err = None;
            loop {
                match lib.sqlite3_step(stmt) {
                    Ok(Step::Row) => {
                        let mut row = String::new();
                        for i in 0..nc {
                            if i > 0 { row.push('|'); }
                            let dt = lib.sqlite3_column_type(stmt, i as i32);
                            if dt == Datatype::SQLITE_NULL {
                                row.push_str("NULL");
                            } else if dt == Datatype::SQLITE_BLOB {
                                let b = lib.sqlite3_column_blob(stmt, i as i32).unwrap_or(&[]);
                                row.push_str(&format!("BLOB({})", b.len()));
                                if b.len() <= 16 {
                                    for byte in b { row.push_str(&format!("{byte:02x}")); }
                                }
                            } else if let Some(b) = lib.sqlite3_column_blob(stmt, i as i32) {
                                row.push_str(&String::from_utf8_lossy(b));
                            }
                        }
                        out.push(row);
                    }
                    Ok(Step::Done) => break,
                    Err(e) => {
                        let m = e.message.unwrap_or_else(|| lib.sqlite3_errstr(ResultCode(e.code)).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
                        err = Some((e.extended_code, m));
                        break;
                    }
                }
            }
            let fin = lib.sqlite3_finalize(stmt).map_err(|e| {
                let m = e.message.unwrap_or_else(|| lib.sqlite3_errstr(ResultCode(e.code)).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
                (e.extended_code, m)
            });
            if let Some(e) = err { return Err(e); }
            fin?;
        }
        if tail.len() >= rest.len() { break; }
        rest = tail;
    }
    Ok(out)
}

fn utf16_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn read_c_u16_nul(p: *const u16) -> Vec<u16> {
    if p.is_null() { return Vec::new(); }
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        let v = *p.add(i);
        if v == 0 { break; }
        out.push(v);
        i += 1;
    }
    out
}

fn map_ox_err(lib: &mut Library<'static>, e: OxError) -> (i32, String) {
    let m = e.message.unwrap_or_else(|| {
        lib.sqlite3_errstr(ResultCode(e.code)).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    });
    (e.extended_code, m)
}

// ---------- Suite 1: UTF-16 ----------

extern "C" fn c_rev_coll(_arg: *mut c_void, na: c_int, pa: *const c_void, nb: c_int, pb: *const c_void) -> c_int {
    let a = unsafe { slice::from_raw_parts(pa as *const u8, na.max(0) as usize) };
    let b = unsafe { slice::from_raw_parts(pb as *const u8, nb.max(0) as usize) };
    b.cmp(a) as c_int
}

extern "C" fn c_len16_fn(ctx: *mut CSqlite3Context, argc: c_int, argv: *mut *mut CSqlite3Value) {
    if argc < 1 { unsafe { sqlite3_result_null(ctx); } return; }
    let n = unsafe { sqlite3_value_bytes(*argv) } as i64;
    unsafe { sqlite3_result_int64(ctx, n); }
}

fn suite_utf16(work_dir: &Path, rep: &mut Reporter) {
    let c_complete_cases = ["SELECT 1;", "SELECT 1", "CREATE TRIGGER t AFTER INSERT ON x BEGIN SELECT 1; END;"];
    for (idx, sql) in c_complete_cases.iter().enumerate() {
        let u = utf16_nul(sql);
        let o = unsafe { sqlite3_complete16(u.as_ptr() as *const c_void) };
        let x = catch_unwind(AssertUnwindSafe(|| {
            let mut lib = Library::new();
            let raw: Vec<u16> = sql.encode_utf16().collect();
            lib.sqlite3_complete16(Some(&raw))
        })).map_err(fmt_panic);
        rep.check_eq("utf16", &format!("complete16_{idx}"), o, x);
    }

    let c_db_path = work_dir.join("u16_orig.db");
    let x_db_path = work_dir.join("u16_ox.db");
    let _ = fs::remove_file(&c_db_path);
    let _ = fs::remove_file(&x_db_path);
    let cu_path = utf16_nul(&c_db_path.to_string_lossy());
    let xu_path: Vec<u16> = x_db_path.to_string_lossy().encode_utf16().collect();

    let mut cdb: *mut CSqlite3 = ptr::null_mut();
    let orc = unsafe { sqlite3_open16(cu_path.as_ptr() as *const c_void, &mut cdb) };
    let x_res = catch_unwind(AssertUnwindSafe(|| -> Result<Vec<(String, i32, Vec<u16>)>, String> {
        let mut lib = Library::new();
        let db = lib.sqlite3_open16(Some(&xu_path)).map_err(|e| format!("{e:?}"))?;
        let mut out = Vec::new();
        let coll_name: Vec<u16> = "REV16".encode_utf16().collect();
        let fn_name: Vec<u16> = "BLEN16".encode_utf16().collect();
        lib.sqlite3_create_collation16(db, Some(&coll_name), TextEncoding::SQLITE_UTF8, Some(Box::new(|_l, a, b| b.cmp(a) as i32))).map_err(|e| format!("{e:?}"))?;
        lib.sqlite3_create_function16(db, Some(&fn_name), 1, FunctionFlags::SQLITE_UTF8, Some(Box::new(|l, ctx, args| {
            if let (Some(c), Some(a0)) = (ctx, args.first()) {
                let n = l.sqlite3_value_bytes(*a0) as i64;
                l.sqlite3_result_int64(c, n);
            }
        })), None, None).map_err(|e| format!("{e:?}"))?;

        let sql_bytes: Vec<u8> = "CREATE TABLE u(id INT PRIMARY KEY, s TEXT);".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect();
        let (st, _) = lib.sqlite3_prepare16_v2(db, Some(&sql_bytes)).map_err(|e| format!("{e:?}"))?;
        if let Some(s) = st { let _ = lib.sqlite3_step(s); let _ = lib.sqlite3_finalize(s); }

        let vals: Vec<(&str, Vec<u8>)> = vec![
            ("ascii", "hello".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect()),
            ("empty", Vec::new()),
            ("cjk", "日本語Ω".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect()),
            ("emoji", "a😀🚀z".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect()),
            ("emb_nul", "ab\0cd".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect()),
            ("unpaired", [0x0041u16, 0xD800, 0x0042].iter().flat_map(|c| c.to_ne_bytes()).collect()),
            ("bom", [0xFEFFu16, 0x0041].iter().flat_map(|c| c.to_ne_bytes()).collect()),
            ("odd_len", vec![0x41u8, 0x00, 0x42]),
        ];
        let ins: Vec<u8> = "INSERT INTO u VALUES (?1, ?2);".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect();
        let (st, _) = lib.sqlite3_prepare16_v2(db, Some(&ins)).map_err(|e| format!("{e:?}"))?;
        let st = st.expect("ins stmt");
        for (i, (_, b)) in vals.iter().enumerate() {
            let _ = lib.sqlite3_reset(st);
            let _ = lib.sqlite3_bind_int64(st, 1, i as i64);
            let _ = lib.sqlite3_bind_text16(st, 2, Some(b));
            let _ = lib.sqlite3_step(st);
        }
        let _ = lib.sqlite3_finalize(st);

        let sel: Vec<u8> = "SELECT s, BLEN16(s) FROM u ORDER BY s COLLATE REV16;".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect();
        let (st, _) = lib.sqlite3_prepare16_v2(db, Some(&sel)).map_err(|e| format!("{e:?}"))?;
        let st = st.expect("sel stmt");
        while let Ok(Step::Row) = lib.sqlite3_step(st) {
            let b16 = lib.sqlite3_column_bytes16(st, 0);
            let t16 = lib.sqlite3_column_text16(st, 0).unwrap_or_default();
            let bl = lib.sqlite3_column_int64(st, 1);
            out.push((format!("bl={bl}"), b16, t16));
        }
        let _ = lib.sqlite3_finalize(st);

        let bad: Vec<u8> = "SELEC 1;".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect();
        let _ = lib.sqlite3_prepare16_v2(db, Some(&bad));
        let e16 = lib.sqlite3_errmsg16(db).unwrap_or_default();
        out.push(("errmsg16".to_string(), e16.len() as i32, e16));
        let _ = lib.sqlite3_close_v2(db);
        Ok(out)
    }));

    let mut orig_out = Vec::new();
    if orc == SQLITE_OK {
        unsafe {
            let cn = utf16_nul("REV16");
            let fnm = utf16_nul("BLEN16");
            sqlite3_create_collation16(cdb, cn.as_ptr() as *const c_void, SQLITE_UTF8_C, ptr::null_mut(), Some(c_rev_coll));
            sqlite3_create_function16(cdb, fnm.as_ptr() as *const c_void, 1, SQLITE_UTF8_C, ptr::null_mut(), Some(c_len16_fn), None, None);
            let ddl: Vec<u8> = "CREATE TABLE u(id INT PRIMARY KEY, s TEXT);".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect();
            let mut st = ptr::null_mut();
            sqlite3_prepare16_v2(cdb, ddl.as_ptr() as *const c_void, ddl.len() as c_int, &mut st, ptr::null_mut());
            sqlite3_step(st);
            sqlite3_finalize(st);

            let vals: Vec<Vec<u8>> = vec![
                "hello".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect(),
                Vec::new(),
                "日本語Ω".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect(),
                "a😀🚀z".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect(),
                "ab\0cd".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect(),
                [0x0041u16, 0xD800, 0x0042].iter().flat_map(|c| c.to_ne_bytes()).collect(),
                [0xFEFFu16, 0x0041].iter().flat_map(|c| c.to_ne_bytes()).collect(),
                vec![0x41u8, 0x00, 0x42],
            ];
            let ins: Vec<u8> = "INSERT INTO u VALUES (?1, ?2);".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect();
            let mut st = ptr::null_mut();
            sqlite3_prepare16_v2(cdb, ins.as_ptr() as *const c_void, ins.len() as c_int, &mut st, ptr::null_mut());
            for (i, b) in vals.iter().enumerate() {
                sqlite3_reset(st);
                sqlite3_bind_int64(st, 1, i as i64);
                sqlite3_bind_text16(st, 2, b.as_ptr() as *const c_void, b.len() as c_int, SQLITE_TRANSIENT);
                sqlite3_step(st);
            }
            sqlite3_finalize(st);

            let sel: Vec<u8> = "SELECT s, BLEN16(s) FROM u ORDER BY s COLLATE REV16;".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect();
            let mut st = ptr::null_mut();
            sqlite3_prepare16_v2(cdb, sel.as_ptr() as *const c_void, sel.len() as c_int, &mut st, ptr::null_mut());
            while sqlite3_step(st) == SQLITE_ROW {
                let b16 = sqlite3_column_bytes16(st, 0);
                let t16 = read_c_u16_nul(sqlite3_column_text16(st, 0));
                let bl = sqlite3_column_int64(st, 1);
                orig_out.push((format!("bl={bl}"), b16, t16));
            }
            sqlite3_finalize(st);

            let bad: Vec<u8> = "SELEC 1;".encode_utf16().flat_map(|c| c.to_ne_bytes()).collect();
            let mut st = ptr::null_mut();
            sqlite3_prepare16_v2(cdb, bad.as_ptr() as *const c_void, bad.len() as c_int, &mut st, ptr::null_mut());
            let e16 = read_c_u16_nul(sqlite3_errmsg16(cdb));
            orig_out.push(("errmsg16".to_string(), e16.len() as i32, e16));
            sqlite3_close_v2(cdb);
        }
    }
    let _ = fs::remove_file(&c_db_path);
    let _ = fs::remove_file(&x_db_path);

    match x_res {
        Ok(Ok(xout)) => rep.check_eq("utf16", "roundtrip_coll_fn_errmsg16", orig_out, Ok(xout)),
        Ok(Err(e)) => rep.record("utf16", "roundtrip_coll_fn_errmsg16", "DIFF", "OK", &e, ""),
        Err(p) => rep.record("utf16", "roundtrip_coll_fn_errmsg16", "PANIC", "OK", &fmt_panic(p), ""),
    }
}

// ---------- Suite 2: Callbacks, hooks, window fn, authorizer, re-entrancy ----------

extern "C" fn c_udf_types(ctx: *mut CSqlite3Context, argc: c_int, argv: *mut *mut CSqlite3Value) {
    if argc < 1 { unsafe { sqlite3_result_null(ctx); } return; }
    let kind = unsafe { sqlite3_value_int64(*argv) };
    unsafe {
        match kind {
            0 => sqlite3_result_int64(ctx, i64::MAX - 5),
            1 => sqlite3_result_double(ctx, 3.25),
            2 => {
                let s = b"udf_text";
                sqlite3_result_text(ctx, s.as_ptr() as *const c_char, s.len() as c_int, SQLITE_TRANSIENT);
            }
            3 => {
                let b = [0xDEu8, 0xAD, 0xBE, 0xEF];
                sqlite3_result_blob(ctx, b.as_ptr() as *const c_void, b.len() as c_int, SQLITE_TRANSIENT);
            }
            4 => sqlite3_result_null(ctx),
            _ => {
                let msg = b"custom_boom";
                sqlite3_result_error(ctx, msg.as_ptr() as *const c_char, msg.len() as c_int);
                sqlite3_result_error_code(ctx, 19);
            }
        }
    }
}

extern "C" fn c_agg_step(ctx: *mut CSqlite3Context, _argc: c_int, argv: *mut *mut CSqlite3Value) {
    unsafe {
        let p = sqlite3_aggregate_context(ctx, 8) as *mut i64;
        if !p.is_null() {
            *p += sqlite3_value_int64(*argv);
        }
    }
}
extern "C" fn c_agg_inv(ctx: *mut CSqlite3Context, _argc: c_int, argv: *mut *mut CSqlite3Value) {
    unsafe {
        let p = sqlite3_aggregate_context(ctx, 8) as *mut i64;
        if !p.is_null() {
            *p -= sqlite3_value_int64(*argv);
        }
    }
}
extern "C" fn c_agg_val(ctx: *mut CSqlite3Context) {
    unsafe {
        let p = sqlite3_aggregate_context(ctx, 8) as *mut i64;
        sqlite3_result_int64(ctx, if p.is_null() { 0 } else { *p });
    }
}
extern "C" fn c_agg_fin(ctx: *mut CSqlite3Context) {
    unsafe {
        let p = sqlite3_aggregate_context(ctx, 0) as *mut i64;
        sqlite3_result_int64(ctx, if p.is_null() { 0 } else { *p });
    }
}

extern "C" fn c_auth(_arg: *mut c_void, code: c_int, a1: *const c_char, a2: *const c_char, _a3: *const c_char, _a4: *const c_char) -> c_int {
    let s1 = if a1.is_null() { "" } else { unsafe { CStr::from_ptr(a1) }.to_str().unwrap_or("") };
    let s2 = if a2.is_null() { "" } else { unsafe { CStr::from_ptr(a2) }.to_str().unwrap_or("") };
    if code == SQLITE_DELETE && s1 == "items" { return SQLITE_DENY; }
    if code == SQLITE_READ && s1 == "items" && s2 == "secret" { return SQLITE_IGNORE; }
    SQLITE_OK
}

#[derive(Default)]
struct HookLog {
    commit_veto: bool,
    rollbacks: usize,
    updates: Vec<(i32, String, i64)>,
    preupdates: Vec<(i32, i32, i32, String)>,
    traces: usize,
    wals: usize,
    progress_calls: usize,
    progress_limit: usize,
}

extern "C" fn c_commit_cb(arg: *mut c_void) -> c_int {
    let log = unsafe { &mut *(arg as *mut HookLog) };
    if log.commit_veto { 1 } else { 0 }
}
extern "C" fn c_rollback_cb(arg: *mut c_void) {
    let log = unsafe { &mut *(arg as *mut HookLog) };
    log.rollbacks += 1;
}
extern "C" fn c_update_cb(arg: *mut c_void, op: c_int, _db: *const c_char, tbl: *const c_char, rowid: i64) {
    let log = unsafe { &mut *(arg as *mut HookLog) };
    let t = if tbl.is_null() { String::new() } else { unsafe { CStr::from_ptr(tbl) }.to_string_lossy().into_owned() };
    log.updates.push((op, t, rowid));
}
extern "C" fn c_preupdate_cb(arg: *mut c_void, db: *mut CSqlite3, op: c_int, _dbn: *const c_char, tbl: *const c_char, _old: i64, _new: i64) {
    let log = unsafe { &mut *(arg as *mut HookLog) };
    let cnt = unsafe { sqlite3_preupdate_count(db) };
    let dep = unsafe { sqlite3_preupdate_depth(db) };
    let t = if tbl.is_null() { String::new() } else { unsafe { CStr::from_ptr(tbl) }.to_string_lossy().into_owned() };
    let mut val_s = String::new();
    let mut pv: *mut CSqlite3Value = ptr::null_mut();
    let rc = if op == SQLITE_DELETE {
        unsafe { sqlite3_preupdate_old(db, 1, &mut pv) }
    } else {
        unsafe { sqlite3_preupdate_new(db, 1, &mut pv) }
    };
    if rc == SQLITE_OK && !pv.is_null() {
        let p = unsafe { sqlite3_value_text(pv) };
        if !p.is_null() {
            val_s = unsafe { CStr::from_ptr(p as *const c_char) }.to_string_lossy().into_owned();
        }
    }
    log.preupdates.push((op, cnt, dep, format!("{t}:{val_s}")));
}
extern "C" fn c_trace_cb(m: u32, arg: *mut c_void, _p: *mut c_void, _x: *mut c_void) -> c_int {
    if m == SQLITE_TRACE_STMT_C {
        let log = unsafe { &mut *(arg as *mut HookLog) };
        log.traces += 1;
    }
    0
}
extern "C" fn c_wal_cb(arg: *mut c_void, _db: *mut CSqlite3, _zdb: *const c_char, _pages: c_int) -> c_int {
    let log = unsafe { &mut *(arg as *mut HookLog) };
    log.wals += 1;
    0
}
extern "C" fn c_prog_cb(arg: *mut c_void) -> c_int {
    let log = unsafe { &mut *(arg as *mut HookLog) };
    log.progress_calls += 1;
    if log.progress_calls >= log.progress_limit { 1 } else { 0 }
}

extern "C" {
    fn sqlite3_user_data(ctx: *mut CSqlite3Context) -> *mut c_void;
}
extern "C" fn c_nested_sel(ctx: *mut CSqlite3Context, _argc: c_int, _argv: *mut *mut CSqlite3Value) {
    let db = unsafe { sqlite3_user_data(ctx) } as *mut CSqlite3;
    match c_exec(db, "SELECT count(*) FROM items;") {
        Ok(rows) if !rows.is_empty() => {
            let v: i64 = rows[0].parse().unwrap_or(-1);
            unsafe { sqlite3_result_int64(ctx, v); }
        }
        _ => unsafe { sqlite3_result_int64(ctx, -99); },
    }
}

fn suite_callbacks(work_dir: &Path, rep: &mut Reporter) {
    let c_db_path = work_dir.join("cb_orig.db");
    let x_db_path = work_dir.join("cb_ox.db");
    let _ = fs::remove_file(&c_db_path);
    let _ = fs::remove_file(&x_db_path);

    let run_orig = || -> (Vec<String>, Vec<String>, Vec<(i32, String, i64)>, Vec<(i32, i32, i32, String)>, usize, usize, usize, i32) {
        let mut db: *mut CSqlite3 = ptr::null_mut();
        let cp = CString::new(c_db_path.to_string_lossy().as_ref()).unwrap();
        unsafe { sqlite3_open_v2(cp.as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null()); }
        let mut hlog = Box::new(HookLog { progress_limit: 5, ..Default::default() });
        let hptr = &mut *hlog as *mut HookLog as *mut c_void;
        unsafe {
            sqlite3_create_function_v2(db, c"udf_t".as_ptr(), 1, SQLITE_UTF8_C | SQLITE_DETERMINISTIC_C, ptr::null_mut(), Some(c_udf_types), None, None, None);
            sqlite3_create_function_v2(db, c"mysum".as_ptr(), 1, SQLITE_UTF8_C, ptr::null_mut(), None, Some(c_agg_step), Some(c_agg_fin), None);
            sqlite3_create_window_function(db, c"wsum".as_ptr(), 1, SQLITE_UTF8_C, ptr::null_mut(), Some(c_agg_step), Some(c_agg_fin), Some(c_agg_val), Some(c_agg_inv), None);
            sqlite3_create_collation_v2(db, c"REVC".as_ptr(), SQLITE_UTF8_C, ptr::null_mut(), Some(c_rev_coll), None);
            sqlite3_create_function_v2(db, c"nested_cnt".as_ptr(), 0, SQLITE_UTF8_C, db as *mut c_void, Some(c_nested_sel), None, None, None);
            sqlite3_commit_hook(db, Some(c_commit_cb), hptr);
            sqlite3_rollback_hook(db, Some(c_rollback_cb), hptr);
            sqlite3_update_hook(db, Some(c_update_cb), hptr);
            sqlite3_preupdate_hook(db, Some(c_preupdate_cb), hptr);
            sqlite3_trace_v2(db, SQLITE_TRACE_STMT_C, Some(c_trace_cb), hptr);
            sqlite3_wal_hook(db, Some(c_wal_cb), hptr);
        }
        let mut out = Vec::new();
        let mut errs = Vec::new();
        out.extend(c_exec(db, "PRAGMA journal_mode=WAL; CREATE TABLE items(id INT PRIMARY KEY, grp TEXT, v INT, secret TEXT);").unwrap());
        out.extend(c_exec(db, "INSERT INTO items VALUES (1,'a',10,'s1'),(2,'a',20,'s2'),(3,'b',30,'s3'),(4,'b',40,'s4');").unwrap());
        out.extend(c_exec(db, "SELECT udf_t(0), udf_t(1), udf_t(2), udf_t(3), udf_t(4);").unwrap());
        if let Err(e) = c_exec(db, "SELECT udf_t(9);") { errs.push(format!("udf_err:{}", e.0)); }
        out.extend(c_exec(db, "SELECT grp, mysum(v) FROM items GROUP BY grp ORDER BY grp COLLATE REVC;").unwrap());
        out.extend(c_exec(db, "SELECT mysum(v) FROM items WHERE 0;").unwrap());
        out.extend(c_exec(db, "SELECT id, wsum(v) OVER (ORDER BY id ROWS BETWEEN 1 PRECEDING AND 1 FOLLOWING) FROM items ORDER BY id;").unwrap());
        out.extend(c_exec(db, "SELECT nested_cnt();").unwrap());
        // Recursive trigger
        c_exec(db, "PRAGMA recursive_triggers=ON; CREATE TABLE rt(n INT); CREATE TRIGGER tr AFTER INSERT ON rt WHEN NEW.n < 15 BEGIN INSERT INTO rt VALUES (NEW.n + 1); END; INSERT INTO rt VALUES (1);").unwrap();
        out.extend(c_exec(db, "SELECT count(*), max(n) FROM rt;").unwrap());
        // Commit hook veto
        hlog.commit_veto = true;
        if let Err(e) = c_exec(db, "BEGIN; INSERT INTO items VALUES (99,'z',99,'x'); COMMIT;") {
            errs.push(format!("veto:{}", e.0));
        }
        hlog.commit_veto = false;
        // Authorizer
        unsafe { sqlite3_set_authorizer(db, Some(c_auth), ptr::null_mut()); }
        out.extend(c_exec(db, "SELECT id, secret FROM items WHERE id=1;").unwrap());
        if let Err(e) = c_exec(db, "DELETE FROM items WHERE id=1;") { errs.push(format!("auth:{}", e.0)); }
        unsafe { sqlite3_set_authorizer(db, None, ptr::null_mut()); }
        // Progress handler interrupt
        hlog.progress_calls = 0;
        unsafe { sqlite3_progress_handler(db, 10, Some(c_prog_cb), hptr); }
        let intr_rc = match c_exec(db, "WITH RECURSIVE r(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM r WHERE x<100000) SELECT sum(x) FROM r;") {
            Ok(_) => 0,
            Err((c, _)) => c,
        };
        unsafe {
            sqlite3_progress_handler(db, 0, None, ptr::null_mut());
            sqlite3_close_v2(db);
        }
        (out, errs, hlog.updates.clone(), hlog.preupdates.clone(), hlog.rollbacks, hlog.wals, usize::from(hlog.traces > 0), intr_rc)
    };

    let orig_res = run_orig();

    let ox_res = catch_unwind(AssertUnwindSafe(|| -> Result<_, String> {
        let mut lib = Library::new();
        let db = lib.sqlite3_open_v2(x_db_path.to_string_lossy().as_ref(), OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0), None).map_err(|e| format!("{e:?}"))?;
        let hlog = Arc::new(Mutex::new(HookLog { progress_limit: 5, ..Default::default() }));

        lib.sqlite3_create_function_v2(db, "udf_t", 1, FunctionFlags(FunctionFlags::SQLITE_UTF8.0 | FunctionFlags::SQLITE_DETERMINISTIC.0), Some(Box::new(|l, ctx, args| {
            let (Some(c), Some(a0)) = (ctx, args.first()) else { return };
            match l.sqlite3_value_int64(*a0) {
                0 => l.sqlite3_result_int64(c, i64::MAX - 5),
                1 => l.sqlite3_result_double(c, 3.25),
                2 => l.sqlite3_result_text(c, Some(b"udf_text")),
                3 => l.sqlite3_result_blob(c, Some(&[0xDE, 0xAD, 0xBE, 0xEF])),
                4 => l.sqlite3_result_null(c),
                _ => {
                    l.sqlite3_result_error(c, Some(b"custom_boom"));
                    l.sqlite3_result_error_code(c, 19);
                }
            }
        })), None, None).map_err(|e| format!("{e:?}"))?;

        let agg_step = |l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]| {
            let (Some(c), Some(a0)) = (ctx, args.first()) else { return };
            let v = l.sqlite3_value_int64(*a0);
            if let Some(buf) = l.sqlite3_aggregate_context(c, 8) {
                let cur = i64::from_ne_bytes(buf[..8].try_into().unwrap());
                buf[..8].copy_from_slice(&(cur + v).to_ne_bytes());
            }
        };
        let agg_inv = |l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]| {
            let (Some(c), Some(a0)) = (ctx, args.first()) else { return };
            let v = l.sqlite3_value_int64(*a0);
            if let Some(buf) = l.sqlite3_aggregate_context(c, 8) {
                let cur = i64::from_ne_bytes(buf[..8].try_into().unwrap());
                buf[..8].copy_from_slice(&(cur - v).to_ne_bytes());
            }
        };
        let agg_val = |l: &mut Library, ctx: Option<Handle<sqlite3_context>>| {
            let Some(c) = ctx else { return };
            let cur = l.sqlite3_aggregate_context(c, 8).map(|b| i64::from_ne_bytes(b[..8].try_into().unwrap())).unwrap_or(0);
            l.sqlite3_result_int64(c, cur);
        };
        let agg_fin = |l: &mut Library, ctx: Option<Handle<sqlite3_context>>| {
            let Some(c) = ctx else { return };
            let cur = if l.sqlite3_aggregate_context(c, 0).is_some() {
                let b = l.sqlite3_aggregate_context(c, 8).unwrap();
                i64::from_ne_bytes(b[..8].try_into().unwrap())
            } else {
                0
            };
            l.sqlite3_result_int64(c, cur);
        };
        lib.sqlite3_create_function_v2(db, "mysum", 1, FunctionFlags::SQLITE_UTF8, None, Some(Box::new(agg_step)), Some(Box::new(agg_fin))).map_err(|e| format!("{e:?}"))?;
        lib.sqlite3_create_window_function(db, "wsum", 1, FunctionFlags::SQLITE_UTF8, Some(Box::new(agg_step)), Some(Box::new(agg_fin)), Some(Box::new(agg_val)), Some(Box::new(agg_inv))).map_err(|e| format!("{e:?}"))?;
        lib.sqlite3_create_collation_v2(db, "REVC", TextEncoding::SQLITE_UTF8, Some(Box::new(|_l, a, b| b.cmp(a) as i32))).map_err(|e| format!("{e:?}"))?;
        lib.sqlite3_create_function_v2(db, "nested_cnt", 0, FunctionFlags::SQLITE_UTF8, Some(Box::new(move |l, ctx, _args| {
            let Some(c) = ctx else { return };
            let mut v = -99i64;
            if let Ok((Some(st), _)) = l.sqlite3_prepare_v2(db, Some(b"SELECT count(*) FROM items;")) {
                if let Ok(Step::Row) = l.sqlite3_step(st) {
                    v = l.sqlite3_column_int64(st, 0);
                }
                let _ = l.sqlite3_finalize(st);
            }
            l.sqlite3_result_int64(c, v);
        })), None, None).map_err(|e| format!("{e:?}"))?;

        let l1 = hlog.clone();
        lib.sqlite3_commit_hook(db, Some(Box::new(move |_l| if l1.lock().unwrap().commit_veto { 1 } else { 0 })));
        let l2 = hlog.clone();
        lib.sqlite3_rollback_hook(db, Some(Box::new(move |_l| { l2.lock().unwrap().rollbacks += 1; })));
        let l3 = hlog.clone();
        lib.sqlite3_update_hook(db, Some(Box::new(move |_l, op, _d, t, r| {
            l3.lock().unwrap().updates.push((op, t.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), r));
        })));
        let l4 = hlog.clone();
        lib.sqlite3_preupdate_hook(db, Some(Box::new(move |l, d_opt, op, _dn, tbl, _old, _new| {
            let Some(d) = d_opt else { return };
            let cnt = l.sqlite3_preupdate_count(d);
            let dep = l.sqlite3_preupdate_depth(d);
            let t = tbl.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let vres = if op == SQLITE_DELETE { l.sqlite3_preupdate_old(d, 1) } else { l.sqlite3_preupdate_new(d, 1) };
            let val_s = match vres {
                Ok(Some(pv)) => l.sqlite3_value_text(pv).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                _ => String::new(),
            };
            l4.lock().unwrap().preupdates.push((op, cnt, dep, format!("{t}:{val_s}")));
        })));
        let l5 = hlog.clone();
        lib.sqlite3_trace_v2(db, TraceFlags::SQLITE_TRACE_STMT, Some(Box::new(move |_l, ev| {
            if matches!(ev, TraceEvent::Stmt { .. }) { l5.lock().unwrap().traces += 1; }
            0
        }))).map_err(|e| format!("{e:?}"))?;
        let l6 = hlog.clone();
        lib.sqlite3_wal_hook(db, Some(Box::new(move |_l, _d, _z, _p| { l6.lock().unwrap().wals += 1; 0 })));

        let mut out = Vec::new();
        let mut errs = Vec::new();
        out.extend(ox_exec(&mut lib, db, "PRAGMA journal_mode=WAL; CREATE TABLE items(id INT PRIMARY KEY, grp TEXT, v INT, secret TEXT);").map_err(|e| format!("{e:?}"))?);
        out.extend(ox_exec(&mut lib, db, "INSERT INTO items VALUES (1,'a',10,'s1'),(2,'a',20,'s2'),(3,'b',30,'s3'),(4,'b',40,'s4');").map_err(|e| format!("{e:?}"))?);
        out.extend(ox_exec(&mut lib, db, "SELECT udf_t(0), udf_t(1), udf_t(2), udf_t(3), udf_t(4);").map_err(|e| format!("{e:?}"))?);
        if let Err(e) = ox_exec(&mut lib, db, "SELECT udf_t(9);") { errs.push(format!("udf_err:{}", e.0)); }
        out.extend(ox_exec(&mut lib, db, "SELECT grp, mysum(v) FROM items GROUP BY grp ORDER BY grp COLLATE REVC;").map_err(|e| format!("{e:?}"))?);
        out.extend(ox_exec(&mut lib, db, "SELECT mysum(v) FROM items WHERE 0;").map_err(|e| format!("{e:?}"))?);
        out.extend(ox_exec(&mut lib, db, "SELECT id, wsum(v) OVER (ORDER BY id ROWS BETWEEN 1 PRECEDING AND 1 FOLLOWING) FROM items ORDER BY id;").map_err(|e| format!("{e:?}"))?);
        out.extend(ox_exec(&mut lib, db, "SELECT nested_cnt();").map_err(|e| format!("{e:?}"))?);
        ox_exec(&mut lib, db, "PRAGMA recursive_triggers=ON; CREATE TABLE rt(n INT); CREATE TRIGGER tr AFTER INSERT ON rt WHEN NEW.n < 15 BEGIN INSERT INTO rt VALUES (NEW.n + 1); END; INSERT INTO rt VALUES (1);").map_err(|e| format!("{e:?}"))?;
        out.extend(ox_exec(&mut lib, db, "SELECT count(*), max(n) FROM rt;").map_err(|e| format!("{e:?}"))?);
        hlog.lock().unwrap().commit_veto = true;
        if let Err(e) = ox_exec(&mut lib, db, "BEGIN; INSERT INTO items VALUES (99,'z',99,'x'); COMMIT;") {
            errs.push(format!("veto:{}", e.0));
        }
        hlog.lock().unwrap().commit_veto = false;
        lib.sqlite3_set_authorizer(db, Some(Box::new(|_l, code, a1, a2, _a3, _a4| {
            let s1 = a1.map(|s| s.to_str().unwrap_or("")).unwrap_or("");
            let s2 = a2.map(|s| s.to_str().unwrap_or("")).unwrap_or("");
            if code == SQLITE_DELETE && s1 == "items" { return SQLITE_DENY; }
            if code == SQLITE_READ && s1 == "items" && s2 == "secret" { return SQLITE_IGNORE; }
            SQLITE_OK
        }))).map_err(|e| format!("{e:?}"))?;
        out.extend(ox_exec(&mut lib, db, "SELECT id, secret FROM items WHERE id=1;").map_err(|e| format!("{e:?}"))?);
        if let Err(e) = ox_exec(&mut lib, db, "DELETE FROM items WHERE id=1;") { errs.push(format!("auth:{}", e.0)); }
        lib.sqlite3_set_authorizer(db, None).map_err(|e| format!("{e:?}"))?;
        hlog.lock().unwrap().progress_calls = 0;
        let l7 = hlog.clone();
        lib.sqlite3_progress_handler(db, 10, Some(Box::new(move |_l| {
            let mut g = l7.lock().unwrap();
            g.progress_calls += 1;
            if g.progress_calls >= g.progress_limit { 1 } else { 0 }
        })));
        let intr_rc = match ox_exec(&mut lib, db, "WITH RECURSIVE r(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM r WHERE x<100000) SELECT sum(x) FROM r;") {
            Ok(_) => 0,
            Err((c, _)) => c,
        };
        lib.sqlite3_progress_handler(db, 0, None);
        let _ = lib.sqlite3_close_v2(db);
        let g = hlog.lock().unwrap();
        Ok((out, errs, g.updates.clone(), g.preupdates.clone(), g.rollbacks, g.wals, usize::from(g.traces > 0), intr_rc))
    }));

    let _ = fs::remove_file(&c_db_path);
    let _ = fs::remove_file(&x_db_path);
    match ox_res {
        Ok(Ok(xres)) => rep.check_eq("callbacks", "udf_agg_win_coll_hooks_auth_reent", orig_res, Ok(xres)),
        Ok(Err(e)) => rep.record("callbacks", "udf_agg_win_coll_hooks_auth_reent", "DIFF", "OK", &e, ""),
        Err(p) => rep.record("callbacks", "udf_agg_win_coll_hooks_auth_reent", "PANIC", "OK", &fmt_panic(p), ""),
    }
}

// ---------- Suite 3: Incremental Blob I/O ----------

fn suite_blob_io(rep: &mut Reporter) {
    let orig_res = {
        let mut db = ptr::null_mut();
        unsafe { sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null()); }
        c_exec(db, "CREATE TABLE b(id INT PRIMARY KEY, data BLOB); INSERT INTO b VALUES (1, zeroblob(2097152)), (2, zeroblob(16));").unwrap();
        let mut bh = ptr::null_mut();
        let rc_ro = unsafe { sqlite3_blob_open(db, c"main".as_ptr(), c"b".as_ptr(), c"data".as_ptr(), 1, 0, &mut bh) };
        let sz = unsafe { sqlite3_blob_bytes(bh) };
        let ro_wr = unsafe { sqlite3_blob_write(bh, b"x".as_ptr() as *const c_void, 1, 0) };
        unsafe { sqlite3_blob_close(bh); }

        let mut bh = ptr::null_mut();
        unsafe { sqlite3_blob_open(db, c"main".as_ptr(), c"b".as_ptr(), c"data".as_ptr(), 1, 1, &mut bh); }
        let pat = b"HELLO_BLOB_2MB!";
        unsafe { sqlite3_blob_write(bh, pat.as_ptr() as *const c_void, pat.len() as c_int, 0); }
        unsafe { sqlite3_blob_write(bh, pat.as_ptr() as *const c_void, pat.len() as c_int, 1_048_576); }
        unsafe { sqlite3_blob_write(bh, pat.as_ptr() as *const c_void, pat.len() as c_int, 2_097_152 - pat.len() as c_int); }
        let mut rbuf = vec![0u8; pat.len()];
        unsafe { sqlite3_blob_read(bh, rbuf.as_mut_ptr() as *mut c_void, pat.len() as c_int, 1_048_576); }
        let oob = unsafe { sqlite3_blob_read(bh, rbuf.as_mut_ptr() as *mut c_void, 8, 2_097_150) };
        let reop = unsafe { sqlite3_blob_reopen(bh, 2) };
        let sz2 = unsafe { sqlite3_blob_bytes(bh) };
        unsafe { sqlite3_blob_write(bh, b"0123456789abcdef".as_ptr() as *const c_void, 16, 0); }
        c_exec(db, "UPDATE b SET data = zeroblob(16) WHERE id = 2;").unwrap();
        let aborted = unsafe { sqlite3_blob_read(bh, rbuf.as_mut_ptr() as *mut c_void, 4, 0) };
        unsafe {
            sqlite3_blob_close(bh);
            sqlite3_close_v2(db);
        }
        (rc_ro, sz, ro_wr, rbuf, oob, reop, sz2, aborted)
    };

    let ox_res = catch_unwind(AssertUnwindSafe(|| -> Result<_, String> {
        let mut lib = Library::new();
        let db = lib.sqlite3_open_v2(":memory:", OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0), None).map_err(|e| format!("{e:?}"))?;
        ox_exec(&mut lib, db, "CREATE TABLE b(id INT PRIMARY KEY, data BLOB); INSERT INTO b VALUES (1, zeroblob(2097152)), (2, zeroblob(16));").map_err(|e| format!("{e:?}"))?;
        let bh = lib.sqlite3_blob_open(db, "main", "b", "data", 1, 0).map_err(|e| format!("{e:?}"))?;
        let sz = lib.sqlite3_blob_bytes(bh);
        let ro_wr = lib.sqlite3_blob_write(bh, b"x", 0).err().map(|e| e.code).unwrap_or(0);
        let _ = lib.sqlite3_blob_close(bh);

        let bh = lib.sqlite3_blob_open(db, "main", "b", "data", 1, 1).map_err(|e| format!("{e:?}"))?;
        let pat = b"HELLO_BLOB_2MB!";
        lib.sqlite3_blob_write(bh, pat, 0).map_err(|e| format!("{e:?}"))?;
        lib.sqlite3_blob_write(bh, pat, 1_048_576).map_err(|e| format!("{e:?}"))?;
        lib.sqlite3_blob_write(bh, pat, 2_097_152 - pat.len() as i32).map_err(|e| format!("{e:?}"))?;
        let mut rbuf = vec![0u8; pat.len()];
        lib.sqlite3_blob_read(bh, &mut rbuf, 1_048_576).map_err(|e| format!("{e:?}"))?;
        let mut obuf = [0u8; 8];
        let oob = lib.sqlite3_blob_read(bh, &mut obuf, 2_097_150).err().map(|e| e.code).unwrap_or(0);
        let reop = lib.sqlite3_blob_reopen(bh, 2).err().map(|e| e.code).unwrap_or(0);
        let sz2 = lib.sqlite3_blob_bytes(bh);
        lib.sqlite3_blob_write(bh, b"0123456789abcdef", 0).map_err(|e| format!("{e:?}"))?;
        ox_exec(&mut lib, db, "UPDATE b SET data = zeroblob(16) WHERE id = 2;").map_err(|e| format!("{e:?}"))?;
        let mut abuf = [0u8; 4];
        let aborted = lib.sqlite3_blob_read(bh, &mut abuf, 0).err().map(|e| e.code).unwrap_or(0);
        let _ = lib.sqlite3_blob_close(bh);
        let _ = lib.sqlite3_close_v2(db);
        Ok((0i32, sz, ro_wr, rbuf, oob, reop, sz2, aborted))
    }));

    match ox_res {
        Ok(Ok(xres)) => rep.check_eq("blob_io", "open_rw_2mb_reopen_oob_abort", orig_res, Ok(xres)),
        Ok(Err(e)) => rep.record("blob_io", "open_rw_2mb_reopen_oob_abort", "DIFF", "OK", &e, ""),
        Err(p) => rep.record("blob_io", "open_rw_2mb_reopen_oob_abort", "PANIC", "OK", &fmt_panic(p), ""),
    }
}

// ---------- Suite 4: Serialize / Deserialize + OOM / 60 MiB panic probes ----------

fn suite_serialize_oom_probes(rep: &mut Reporter) {
    // 1. Bidirectional cross-engine serialize/deserialize + expanded/normalized SQL
    let mut orig_bytes = Vec::new();
    let mut orig_exp_norm = Vec::new();
    unsafe {
        let mut db = ptr::null_mut();
        sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null());
        c_exec(db, "CREATE TABLE s(id INT PRIMARY KEY, t TEXT, f REAL, b BLOB); INSERT INTO s VALUES (1,'hi''there',1.5,X'AABB');").unwrap();
        let mut sz = 0i64;
        let p = sqlite3_serialize(db, c"main".as_ptr(), &mut sz, 0);
        if !p.is_null() && sz > 0 {
            orig_bytes = slice::from_raw_parts(p, sz as usize).to_vec();
            sqlite3_free(p as *mut c_void);
        }
        let mut st = ptr::null_mut();
        sqlite3_prepare_v2(db, c"SELECT * FROM s WHERE id=?1 AND t=?2 AND f=?3 AND b=?4 AND ?5 IS NULL;".as_ptr(), -1, &mut st, ptr::null_mut());
        sqlite3_bind_int64(st, 1, 1);
        sqlite3_bind_text(st, 2, c"o'brien".as_ptr(), 7, SQLITE_TRANSIENT);
        sqlite3_bind_double(st, 3, 2.5);
        sqlite3_bind_blob(st, 4, b"\x01\x02".as_ptr() as *const c_void, 2, SQLITE_TRANSIENT);
        sqlite3_bind_null(st, 5);
        let exp = sqlite3_expanded_sql(st);
        let norm = sqlite3_normalized_sql(st);
        orig_exp_norm.push(if exp.is_null() { String::new() } else { CStr::from_ptr(exp).to_string_lossy().into_owned() });
        orig_exp_norm.push(if norm.is_null() { String::new() } else { CStr::from_ptr(norm).to_string_lossy().into_owned() });
        if !exp.is_null() { sqlite3_free(exp as *mut c_void); }
        sqlite3_finalize(st);
        sqlite3_close_v2(db);
    }

    let ox_ser_res = catch_unwind(AssertUnwindSafe(|| -> Result<(Vec<String>, Vec<u8>, Vec<String>, i32, usize), String> {
        let mut lib = Library::new();
        let db = lib.sqlite3_open_v2(":memory:", OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0), None).map_err(|e| format!("{e:?}"))?;
        let mut buf = orig_bytes.clone();
        lib.sqlite3_deserialize(db, Some("main"), Some(&mut buf), orig_bytes.len() as i64, DeserializeFlags(DeserializeFlags::SQLITE_DESERIALIZE_FREEONCLOSE.0 | DeserializeFlags::SQLITE_DESERIALIZE_RESIZEABLE.0)).map_err(|e| format!("{e:?}"))?;
        let rows_from_orig = ox_exec(&mut lib, db, "PRAGMA integrity_check; SELECT id, t, f, b FROM s;").map_err(|e| format!("{e:?}"))?;
        ox_exec(&mut lib, db, "WITH RECURSIVE c(n) AS (SELECT 10 UNION ALL SELECT n+1 FROM c WHERE n < 510) INSERT INTO s SELECT n, 'g', 1.0, X'01' FROM c;").map_err(|e| format!("{e:?}"))?;
        let grown_cnt: usize = ox_exec(&mut lib, db, "SELECT count(*) FROM s;").map_err(|e| format!("{e:?}"))?[0].parse().unwrap_or(0);

        let (h_opt, sz) = lib.sqlite3_serialize(db, Some("main"), SerializeFlags(0));
        let ox_bytes = match h_opt {
            Some(h) if sz > 0 => {
                let v = lib.alloc_bytes(h, sz as usize).to_vec();
                lib.sqlite3_free(h);
                v
            }
            _ => Vec::new(),
        };

        let mut ro_buf = orig_bytes.clone();
        let db_ro = lib.sqlite3_open_v2(":memory:", OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0), None).map_err(|e| format!("{e:?}"))?;
        lib.sqlite3_deserialize(db_ro, Some("main"), Some(&mut ro_buf), orig_bytes.len() as i64, DeserializeFlags(DeserializeFlags::SQLITE_DESERIALIZE_FREEONCLOSE.0 | DeserializeFlags::SQLITE_DESERIALIZE_READONLY.0)).map_err(|e| format!("{e:?}"))?;
        let ro_err = ox_exec(&mut lib, db_ro, "INSERT INTO s VALUES (9,'x',0,NULL);").err().map(|e| e.0).unwrap_or(0);
        let _ = lib.sqlite3_close_v2(db_ro);

        let (st_opt, _) = lib.sqlite3_prepare_v2(db, Some(b"SELECT * FROM s WHERE id=?1 AND t=?2 AND f=?3 AND b=?4 AND ?5 IS NULL;")).map_err(|e| format!("{e:?}"))?;
        let st = st_opt.expect("st");
        let _ = lib.sqlite3_bind_int64(st, 1, 1);
        let _ = lib.sqlite3_bind_text(st, 2, Some(b"o'brien"));
        let _ = lib.sqlite3_bind_double(st, 3, 2.5);
        let _ = lib.sqlite3_bind_blob(st, 4, Some(b"\x01\x02"));
        let _ = lib.sqlite3_bind_null(st, 5);
        let exp = lib.sqlite3_expanded_sql(st).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let norm = lib.sqlite3_normalized_sql(st).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let _ = lib.sqlite3_finalize(st);
        let _ = lib.sqlite3_close_v2(db);
        Ok((rows_from_orig, ox_bytes, vec![exp, norm], ro_err, grown_cnt))
    }));

    match ox_ser_res {
        Ok(Ok((rows, ox_bytes, exp_norm, ro_err, grown_cnt))) => {
            rep.check_eq("serialize", "ox_reads_orig_ser", vec!["ok".to_string(), "1|hi'there|1.5|BLOB(2)aabb".to_string()], Ok(rows));
            rep.check_eq("serialize", "expanded_normalized_sql", orig_exp_norm, Ok(exp_norm));
            rep.check_eq("serialize", "readonly_err", 8i32, Ok(ro_err));
            rep.check_eq("serialize", "resizeable_500_rows", 502usize, Ok(grown_cnt));
            let orig_reads_ox = unsafe {
                let mut db = ptr::null_mut();
                sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null());
                let p = sqlite3_malloc64(ox_bytes.len().max(1) as u64) as *mut u8;
                ptr::copy_nonoverlapping(ox_bytes.as_ptr(), p, ox_bytes.len());
                let rc = sqlite3_deserialize(db, c"main".as_ptr(), p, ox_bytes.len() as i64, ox_bytes.len() as i64, SQLITE_DESERIALIZE_FREEONCLOSE_C | SQLITE_DESERIALIZE_READONLY_C);
                let out = if rc == SQLITE_OK { c_exec(db, "PRAGMA integrity_check; SELECT count(*) FROM s;") } else { Err((rc, "deser".into())) };
                sqlite3_close_v2(db);
                out
            };
            rep.check_eq("serialize", "orig_reads_ox_ser", Ok(vec!["ok".to_string(), "502".to_string()]), Ok(orig_reads_ox));
        }
        Ok(Err(e)) => rep.record("serialize", "roundtrip", "DIFF", "OK", &e, ""),
        Err(p) => rep.record("serialize", "roundtrip", "PANIC", "OK", &fmt_panic(p), ""),
    }

    // 2. Targeted OOM / 60 MiB panic probes
    let orig_tight = unsafe {
        let mut db = ptr::null_mut();
        sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null());
        let mut buf = orig_bytes.clone();
        sqlite3_hard_heap_limit64(4096);
        let rc = sqlite3_deserialize(
            db,
            c"main".as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as i64,
            buf.len() as i64,
            SQLITE_DESERIALIZE_READONLY_C,
        );
        sqlite3_hard_heap_limit64(0);
        sqlite3_close_v2(db);
        format!("rc={rc}")
    };
    let ox_tight = catch_unwind(AssertUnwindSafe(|| {
        let mut lib = Library::new();
        let db = lib.sqlite3_open_v2(":memory:", OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0), None).unwrap();
        let mut buf = orig_bytes.clone();
        lib.sqlite3_hard_heap_limit64(4096);
        let r = lib.sqlite3_deserialize(
            db,
            Some("main"),
            Some(&mut buf),
            orig_bytes.len() as i64,
            DeserializeFlags::SQLITE_DESERIALIZE_READONLY,
        );
        lib.sqlite3_hard_heap_limit64(0);
        let _ = lib.sqlite3_close_v2(db);
        match r {
            Ok(()) => "rc=0".to_string(),
            Err(e) => format!("rc={}", e.extended_code),
        }
    }));
    match ox_tight {
        Ok(s) => rep.record(
            "serialize_oom",
            "deserialize_under_tight_heap_limit",
            if s == orig_tight { "SAME" } else { "DIFF" },
            &orig_tight,
            &s,
            "no panic",
        ),
        Err(p) => rep.record("serialize_oom", "deserialize_under_tight_heap_limit", "PANIC", &orig_tight, &fmt_panic(p), "panicked instead of returning SQLITE_NOMEM"),
    }

    let mut big60_db = vec![0u8; 60 * 1024 * 1024];
    big60_db[..orig_bytes.len()].copy_from_slice(&orig_bytes);
    let ox_d60 = catch_unwind(AssertUnwindSafe(|| {
        let mut lib = Library::new();
        let db = lib.sqlite3_open_v2(":memory:", OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0), None).unwrap();
        let mut buf = big60_db.clone();
        let r = lib.sqlite3_deserialize(
            db,
            Some("main"),
            Some(&mut buf),
            orig_bytes.len() as i64,
            DeserializeFlags::SQLITE_DESERIALIZE_READONLY,
        );
        let out = match r {
            Ok(()) => {
                let ic = ox_exec(&mut lib, db, "PRAGMA integrity_check;").map(|v| v.join(",")).unwrap_or_else(|e| format!("ERR({})", e.0));
                format!("rc=0 ic={ic}")
            }
            Err(e) => format!("ERR({})", e.extended_code),
        };
        let _ = lib.sqlite3_close_v2(db);
        out
    }));
    let orig_d60 = unsafe {
        let mut db = ptr::null_mut();
        sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null());
        let mut buf = big60_db.clone();
        let rc = sqlite3_deserialize(
            db,
            c"main".as_ptr(),
            buf.as_mut_ptr(),
            orig_bytes.len() as i64,
            buf.len() as i64,
            SQLITE_DESERIALIZE_READONLY_C,
        );
        let ic = if rc == SQLITE_OK {
            c_exec(db, "PRAGMA integrity_check;").map(|v| v.join(",")).unwrap_or_else(|e| format!("ERR({})", e.0))
        } else {
            "skip".to_string()
        };
        sqlite3_close_v2(db);
        format!("rc={rc} ic={ic}")
    };
    match ox_d60 {
        Ok(s) => rep.record("serialize_oom", "deserialize_60mb_fresh_conn", if s == orig_d60 { "SAME" } else { "DIFF" }, &orig_d60, &s, ""),
        Err(p) => rep.record("serialize_oom", "deserialize_60mb_fresh_conn", "PANIC", &orig_d60, &fmt_panic(p), "panicked on 60 MiB deserialize"),
    }

    let big60 = vec![0u8; 60 * 1024 * 1024];
    let ox_bb60 = catch_unwind(AssertUnwindSafe(|| {
        let mut lib = Library::new();
        let db = lib.sqlite3_open_v2(":memory:", OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0), None).unwrap();
        ox_exec(&mut lib, db, "CREATE TABLE t(b BLOB);").unwrap();
        let (st, _) = lib.sqlite3_prepare_v2(db, Some(b"INSERT INTO t VALUES (?1);")).unwrap();
        let st = st.unwrap();
        let r = lib.sqlite3_bind_blob(st, 1, Some(&big60));
        let out = match r {
            Ok(()) => {
                let s = match lib.sqlite3_step(st) { Ok(Step::Done) => SQLITE_DONE, Ok(Step::Row) => SQLITE_ROW, Err(e) => e.extended_code };
                let _ = lib.sqlite3_finalize(st);
                let len = ox_exec(&mut lib, db, "SELECT length(b) FROM t;").map(|v| v.join(",")).unwrap_or_else(|e| format!("ERR({})", e.0));
                format!("rc=0 step={s} len={len}")
            }
            Err(e) => {
                let _ = lib.sqlite3_finalize(st);
                format!("ERR({})", e.extended_code)
            }
        };
        let _ = lib.sqlite3_close_v2(db);
        out
    }));
    let orig_bb60 = unsafe {
        let mut db = ptr::null_mut();
        sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null());
        c_exec(db, "CREATE TABLE t(b BLOB);").unwrap();
        let mut st = ptr::null_mut();
        sqlite3_prepare_v2(db, c"INSERT INTO t VALUES (?1);".as_ptr(), -1, &mut st, ptr::null_mut());
        let rc = sqlite3_bind_blob(st, 1, big60.as_ptr() as *const c_void, big60.len() as c_int, SQLITE_TRANSIENT);
        let s = if rc == SQLITE_OK { sqlite3_step(st) } else { -1 };
        sqlite3_finalize(st);
        let len = if rc == SQLITE_OK && s == SQLITE_DONE {
            c_exec(db, "SELECT length(b) FROM t;").map(|v| v.join(",")).unwrap_or_else(|e| format!("ERR({})", e.0))
        } else {
            "skip".to_string()
        };
        sqlite3_close_v2(db);
        format!("rc={rc} step={s} len={len}")
    };
    match ox_bb60 {
        Ok(s) => rep.record("serialize_oom", "bind_blob_60mb_fresh_conn", if s == orig_bb60 { "SAME" } else { "DIFF" }, &orig_bb60, &s, ""),
        Err(p) => rep.record("serialize_oom", "bind_blob_60mb_fresh_conn", "PANIC", &orig_bb60, &fmt_panic(p), "panicked on 60 MiB bind_blob"),
    }

    let txt60 = vec![b'a'; 60 * 1024 * 1024];
    let ox_bt60 = catch_unwind(AssertUnwindSafe(|| {
        let mut lib = Library::new();
        let db = lib.sqlite3_open_v2(":memory:", OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0), None).unwrap();
        ox_exec(&mut lib, db, "CREATE TABLE t(s TEXT);").unwrap();
        let (st, _) = lib.sqlite3_prepare_v2(db, Some(b"INSERT INTO t VALUES (?1);")).unwrap();
        let st = st.unwrap();
        let r = lib.sqlite3_bind_text(st, 1, Some(&txt60));
        let out = match r {
            Ok(()) => {
                let s = match lib.sqlite3_step(st) { Ok(Step::Done) => SQLITE_DONE, Ok(Step::Row) => SQLITE_ROW, Err(e) => e.extended_code };
                let _ = lib.sqlite3_finalize(st);
                let len = ox_exec(&mut lib, db, "SELECT length(s) FROM t;").map(|v| v.join(",")).unwrap_or_else(|e| format!("ERR({})", e.0));
                format!("rc=0 step={s} len={len}")
            }
            Err(e) => {
                let _ = lib.sqlite3_finalize(st);
                format!("ERR({})", e.extended_code)
            }
        };
        let _ = lib.sqlite3_close_v2(db);
        out
    }));
    let orig_bt60 = unsafe {
        let mut db = ptr::null_mut();
        sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null());
        c_exec(db, "CREATE TABLE t(s TEXT);").unwrap();
        let mut st = ptr::null_mut();
        sqlite3_prepare_v2(db, c"INSERT INTO t VALUES (?1);".as_ptr(), -1, &mut st, ptr::null_mut());
        let rc = sqlite3_bind_text(st, 1, txt60.as_ptr() as *const c_char, txt60.len() as c_int, SQLITE_TRANSIENT);
        let s = if rc == SQLITE_OK { sqlite3_step(st) } else { -1 };
        sqlite3_finalize(st);
        let len = if rc == SQLITE_OK && s == SQLITE_DONE {
            c_exec(db, "SELECT length(s) FROM t;").map(|v| v.join(",")).unwrap_or_else(|e| format!("ERR({})", e.0))
        } else {
            "skip".to_string()
        };
        sqlite3_close_v2(db);
        format!("rc={rc} step={s} len={len}")
    };
    match ox_bt60 {
        Ok(s) => rep.record("serialize_oom", "bind_text_60mb_fresh_conn", if s == orig_bt60 { "SAME" } else { "DIFF" }, &orig_bt60, &s, ""),
        Err(p) => rep.record("serialize_oom", "bind_text_60mb_fresh_conn", "PANIC", &orig_bt60, &fmt_panic(p), "panicked on 60 MiB bind_text"),
    }

    let mut sql60 = Vec::with_capacity(60 * 1024 * 1024 + 18);
    sql60.extend_from_slice(b"SELECT length('");
    sql60.extend_from_slice(&txt60);
    sql60.extend_from_slice(b"');");
    let ox_p60 = catch_unwind(AssertUnwindSafe(|| {
        let mut lib = Library::new();
        let db = lib.sqlite3_open_v2(":memory:", OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0), None).unwrap();
        let r = lib.sqlite3_prepare_v2(db, Some(&sql60));
        let out = match r {
            Ok((Some(st), _)) => {
                let (s, len) = match lib.sqlite3_step(st) {
                    Ok(Step::Row) => (SQLITE_ROW, lib.sqlite3_column_int64(st, 0).to_string()),
                    Ok(Step::Done) => (SQLITE_DONE, "none".to_string()),
                    Err(e) => (e.extended_code, "err".to_string()),
                };
                let _ = lib.sqlite3_finalize(st);
                format!("rc=0 step={s} len={len}")
            }
            Ok((None, _)) => "rc=0 stmt=none".to_string(),
            Err(e) => format!("ERR({})", e.extended_code),
        };
        let _ = lib.sqlite3_close_v2(db);
        out
    }));
    let orig_p60 = unsafe {
        let mut db = ptr::null_mut();
        sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null());
        let mut st = ptr::null_mut();
        let rc = sqlite3_prepare_v2(db, sql60.as_ptr() as *const c_char, sql60.len() as c_int, &mut st, ptr::null_mut());
        let out = if rc == SQLITE_OK && !st.is_null() {
            let s = sqlite3_step(st);
            let len = if s == SQLITE_ROW { sqlite3_column_int64(st, 0).to_string() } else { "none".to_string() };
            sqlite3_finalize(st);
            format!("rc={rc} step={s} len={len}")
        } else {
            if !st.is_null() { sqlite3_finalize(st); }
            format!("rc={rc}")
        };
        sqlite3_close_v2(db);
        out
    };
    match ox_p60 {
        Ok(s) => rep.record("serialize_oom", "prepare_60mb_fresh_conn", if s == orig_p60 { "SAME" } else { "DIFF" }, &orig_p60, &s, ""),
        Err(p) => rep.record("serialize_oom", "prepare_60mb_fresh_conn", "PANIC", &orig_p60, &fmt_panic(p), "panicked on 60 MiB prepare_v2"),
    }
}

// ---------- Suite 5: Session & Changeset ----------

extern "C" fn c_conflict_omit(_arg: *mut c_void, _ct: c_int, _it: *mut CSqlite3ChangesetIter) -> c_int { SQLITE_CHANGESET_OMIT }
extern "C" fn c_conflict_replace(_arg: *mut c_void, _ct: c_int, _it: *mut CSqlite3ChangesetIter) -> c_int { SQLITE_CHANGESET_REPLACE }
extern "C" fn c_conflict_abort(_arg: *mut c_void, _ct: c_int, _it: *mut CSqlite3ChangesetIter) -> c_int { SQLITE_CHANGESET_ABORT }

fn suite_session(rep: &mut Reporter) {
    let schema = "CREATE TABLE r(id INT PRIMARY KEY, s TEXT, b BLOB); CREATE TABLE wr(a INT, b TEXT, c TEXT, PRIMARY KEY(a,b)) WITHOUT ROWID;";
    let edits = "INSERT INTO r VALUES (1,'a',X'0102'),(2,'b',NULL); UPDATE r SET s='a2' WHERE id=1; DELETE FROM r WHERE id=2; INSERT INTO wr VALUES (1,'k1','v1'),(2,'k2','v2'); UPDATE wr SET c='v2b' WHERE a=2 AND b='k2';";

    let (o_cs, o_ps, o_inv, o_grp) = unsafe {
        let mut db = ptr::null_mut();
        sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null());
        c_exec(db, schema).unwrap();
        let mut sess = ptr::null_mut();
        sqlite3session_create(db, c"main".as_ptr(), &mut sess);
        sqlite3session_attach(sess, ptr::null());
        c_exec(db, edits).unwrap();
        let (mut ncs, mut pcs) = (0, ptr::null_mut());
        sqlite3session_changeset(sess, &mut ncs, &mut pcs);
        let cs = if !pcs.is_null() && ncs > 0 { slice::from_raw_parts(pcs as *const u8, ncs as usize).to_vec() } else { Vec::new() };
        if !pcs.is_null() { sqlite3_free(pcs); }
        let (mut nps, mut pps) = (0, ptr::null_mut());
        sqlite3session_patchset(sess, &mut nps, &mut pps);
        let ps = if !pps.is_null() && nps > 0 { slice::from_raw_parts(pps as *const u8, nps as usize).to_vec() } else { Vec::new() };
        if !pps.is_null() { sqlite3_free(pps); }
        let (mut ninv, mut pinv) = (0, ptr::null_mut());
        sqlite3changeset_invert(cs.len() as c_int, cs.as_ptr() as *const c_void, &mut ninv, &mut pinv);
        let inv = if !pinv.is_null() && ninv > 0 { slice::from_raw_parts(pinv as *const u8, ninv as usize).to_vec() } else { Vec::new() };
        if !pinv.is_null() { sqlite3_free(pinv); }
        let mut grp = ptr::null_mut();
        sqlite3changegroup_new(&mut grp);
        let mut cs_mut = cs.clone();
        sqlite3changegroup_add(grp, cs_mut.len() as c_int, cs_mut.as_mut_ptr() as *mut c_void);
        let (mut ng, mut pg) = (0, ptr::null_mut());
        sqlite3changegroup_output(grp, &mut ng, &mut pg);
        let g = if !pg.is_null() && ng > 0 { slice::from_raw_parts(pg as *const u8, ng as usize).to_vec() } else { Vec::new() };
        if !pg.is_null() { sqlite3_free(pg); }
        sqlite3changegroup_delete(grp);
        sqlite3session_delete(sess);
        sqlite3_close_v2(db);
        (cs, ps, inv, g)
    };

    let ox_res = catch_unwind(AssertUnwindSafe(|| -> Result<_, String> {
        let mut lib = Library::new();
        let db = lib.sqlite3_open_v2(":memory:", OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0), None).map_err(|e| format!("{e:?}"))?;
        ox_exec(&mut lib, db, schema).map_err(|e| format!("{e:?}"))?;
        let sess = lib.sqlite3session_create(db, "main").map_err(|e| format!("{e:?}"))?;
        lib.sqlite3session_attach(sess, None).map_err(|e| format!("{e:?}"))?;
        ox_exec(&mut lib, db, edits).map_err(|e| format!("{e:?}"))?;
        let cs = lib.sqlite3session_changeset(sess).map_err(|e| format!("{e:?}"))?.unwrap_or_default();
        let ps = lib.sqlite3session_patchset(sess).map_err(|e| format!("{e:?}"))?.unwrap_or_default();
        let inv = lib.sqlite3changeset_invert(&cs).map_err(|e| format!("{e:?}"))?.unwrap_or_default();
        let grp = lib.sqlite3changegroup_new().map_err(|e| format!("{e:?}"))?;
        let mut cs_mut = cs.clone();
        lib.sqlite3changegroup_add(grp, &mut cs_mut).map_err(|e| format!("{e:?}"))?;
        let g = lib.sqlite3changegroup_output(grp).map_err(|e| format!("{e:?}"))?.unwrap_or_default();
        lib.sqlite3changegroup_delete(grp);
        lib.sqlite3session_delete(sess);

        // Apply orig changeset to fresh ox DB + test conflict modes
        let db2 = lib.sqlite3_open_v2(":memory:", OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0), None).map_err(|e| format!("{e:?}"))?;
        ox_exec(&mut lib, db2, schema).map_err(|e| format!("{e:?}"))?;
        let mut o_mut = o_cs.clone();
        lib.sqlite3changeset_apply(db2, &mut o_mut, None, Some(Box::new(|_l, _ct, _it| SQLITE_CHANGESET_ABORT))).map_err(|e| format!("{e:?}"))?;
        let applied_rows = ox_exec(&mut lib, db2, "SELECT id, s, b FROM r ORDER BY id; SELECT a, b, c FROM wr ORDER BY a, b;").map_err(|e| format!("{e:?}"))?;

        ox_exec(&mut lib, db2, "UPDATE r SET s='conflict' WHERE id=1;").map_err(|e| format!("{e:?}"))?;
        let mut o_mut2 = o_cs.clone();
        lib.sqlite3changeset_apply(db2, &mut o_mut2, None, Some(Box::new(|_l, _ct, _it| SQLITE_CHANGESET_OMIT))).map_err(|e| format!("{e:?}"))?;
        let after_omit = ox_exec(&mut lib, db2, "SELECT s FROM r WHERE id=1;").map_err(|e| format!("{e:?}"))?;
        let mut o_mut3 = o_cs.clone();
        lib.sqlite3changeset_apply(db2, &mut o_mut3, None, Some(Box::new(|_l, _ct, _it| SQLITE_CHANGESET_REPLACE))).map_err(|e| format!("{e:?}"))?;
        let after_rep = ox_exec(&mut lib, db2, "SELECT s FROM r WHERE id=1;").map_err(|e| format!("{e:?}"))?;
        let _ = lib.sqlite3_close_v2(db2);
        let _ = lib.sqlite3_close_v2(db);
        Ok((cs, ps, inv, g, applied_rows, after_omit, after_rep))
    }));

    match ox_res {
        Ok(Ok((x_cs, x_ps, x_inv, x_grp, applied_rows, after_omit, after_rep))) => {
            rep.check_eq("session", "changeset_bytes", o_cs.clone(), Ok(x_cs.clone()));
            rep.check_eq("session", "patchset_bytes", o_ps, Ok(x_ps));
            rep.check_eq("session", "invert_bytes", o_inv, Ok(x_inv));
            rep.check_eq("session", "changegroup_bytes", o_grp, Ok(x_grp));
            // orig applies ox changeset
            let orig_apply = unsafe {
                let mut db = ptr::null_mut();
                sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null());
                c_exec(db, schema).unwrap();
                let mut x_mut = x_cs.clone();
                sqlite3changeset_apply(db, x_mut.len() as c_int, x_mut.as_mut_ptr() as *mut c_void, None, Some(c_conflict_abort), ptr::null_mut());
                let r1 = c_exec(db, "SELECT id, s, b FROM r ORDER BY id; SELECT a, b, c FROM wr ORDER BY a, b;").unwrap();
                c_exec(db, "UPDATE r SET s='conflict' WHERE id=1;").unwrap();
                let mut x_mut2 = x_cs.clone();
                sqlite3changeset_apply(db, x_mut2.len() as c_int, x_mut2.as_mut_ptr() as *mut c_void, None, Some(c_conflict_omit), ptr::null_mut());
                let r2 = c_exec(db, "SELECT s FROM r WHERE id=1;").unwrap();
                let mut x_mut3 = x_cs.clone();
                sqlite3changeset_apply(db, x_mut3.len() as c_int, x_mut3.as_mut_ptr() as *mut c_void, None, Some(c_conflict_replace), ptr::null_mut());
                let r3 = c_exec(db, "SELECT s FROM r WHERE id=1;").unwrap();
                sqlite3_close_v2(db);
                (r1, r2, r3)
            };
            rep.check_eq("session", "cross_apply_and_conflicts", orig_apply, Ok((applied_rows, after_omit, after_rep)));
        }
        Ok(Err(e)) => rep.record("session", "all", "DIFF", "OK", &e, ""),
        Err(p) => rep.record("session", "all", "PANIC", "OK", &fmt_panic(p), ""),
    }
}

// ---------- Suite 6: Math IEEE-754 edges ----------

fn suite_math_edges(rep: &mut Reporter) {
    let inputs = ["0.0", "-0.0", "1.0", "-1.0", "0.5", "-0.5", "2.0", "-2.0", "1e-308", "1e308", "1e20", "1e999", "-1e999", "NULL", "'3.5'"];
    let unary = ["acos", "acosh", "asin", "asinh", "atan", "atanh", "ceil", "cos", "cosh", "degrees", "exp", "floor", "ln", "log10", "log2", "radians", "sin", "sinh", "sqrt", "tan", "tanh", "trunc"];
    let binary = ["atan2", "log", "mod", "pow", "power"];

    let mut exprs: Vec<String> = vec!["pi()".to_string()];
    for f in unary {
        for x in &inputs {
            exprs.push(format!("{f}({x})"));
        }
    }
    for f in binary {
        for (a, b) in [("0.0", "0.0"), ("-0.0", "-1.0"), ("2.0", "10.0"), ("-2.0", "0.5"), ("1e308", "2.0"), ("NULL", "2.0"), ("10.0", "0.0"), ("100.0", "10.0"), ("-5.0", "3.0")] {
            exprs.push(format!("{f}({a}, {b})"));
        }
    }
    exprs.push("log(100.0)".to_string());

    let query_orig = |db: *mut CSqlite3, expr: &str| -> (i32, u64, String) {
        let sql = format!("SELECT {expr};");
        let mut st = ptr::null_mut();
        let rc = unsafe { sqlite3_prepare_v2(db, sql.as_ptr() as *const c_char, sql.len() as c_int, &mut st, ptr::null_mut()) };
        if rc != SQLITE_OK || st.is_null() { return (-rc, 0, "PREP".into()); }
        let s = unsafe { sqlite3_step(st) };
        let res = if s == SQLITE_ROW {
            let ty = unsafe { sqlite3_column_type(st, 0) };
            let bits = match ty {
                SQLITE_INTEGER => (unsafe { sqlite3_column_int64(st, 0) }) as u64,
                SQLITE_FLOAT => (unsafe { sqlite3_column_double(st, 0) }).to_bits(),
                _ => 0,
            };
            let p = unsafe { sqlite3_column_text(st, 0) };
            let n = unsafe { sqlite3_column_bytes(st, 0) }.max(0) as usize;
            let txt = if p.is_null() || n == 0 { String::new() } else { String::from_utf8_lossy(unsafe { slice::from_raw_parts(p, n) }).into_owned() };
            (ty, bits, txt)
        } else {
            (-s, 0, "NO_ROW".into())
        };
        unsafe { sqlite3_finalize(st); }
        res
    };

    let query_ox = |lib: &mut Library<'static>, db: Handle<sqlite3>, expr: &str| -> (i32, u64, String) {
        let sql = format!("SELECT {expr};");
        let Ok((Some(st), _)) = lib.sqlite3_prepare_v2(db, Some(sql.as_bytes())) else { return (-1, 0, "PREP".into()); };
        let res = match lib.sqlite3_step(st) {
            Ok(Step::Row) => {
                let dt = lib.sqlite3_column_type(st, 0);
                let (ty, bits) = if dt == Datatype::SQLITE_INTEGER {
                    (SQLITE_INTEGER, lib.sqlite3_column_int64(st, 0) as u64)
                } else if dt == Datatype::SQLITE_FLOAT {
                    (SQLITE_FLOAT, lib.sqlite3_column_double(st, 0).to_bits())
                } else if dt == Datatype::SQLITE_NULL {
                    (SQLITE_NULL, 0)
                } else if dt == Datatype::SQLITE_TEXT {
                    (SQLITE_TEXT, 0)
                } else {
                    (SQLITE_BLOB, 0)
                };
                let txt = lib.sqlite3_column_text(st, 0).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                (ty, bits, txt)
            }
            _ => (-1, 0, "NO_ROW".into()),
        };
        let _ = lib.sqlite3_finalize(st);
        res
    };

    let mut orig_db = ptr::null_mut();
    unsafe { sqlite3_open_v2(c":memory:".as_ptr(), &mut orig_db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null()); }
    let mut lib = Library::new();
    let ox_db = lib.sqlite3_open_v2(":memory:", OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0), None).unwrap();

    let mut diffs = 0usize;
    for expr in &exprs {
        let o = query_orig(orig_db, expr);
        let x = catch_unwind(AssertUnwindSafe(|| query_ox(&mut lib, ox_db, expr))).map_err(fmt_panic);
        match x {
            Ok(xv) if xv == o => {}
            Ok(xv) => {
                diffs += 1;
                rep.record("math_edges", expr, "DIFF", &format!("{o:?}"), &format!("{xv:?}"), "");
            }
            Err(p) => {
                diffs += 1;
                rep.record("math_edges", expr, "PANIC", &format!("{o:?}"), &p, "");
            }
        }
    }
    if diffs == 0 {
        rep.record("math_edges", &format!("all_{}_exprs", exprs.len()), "SAME", "matched", "matched", "");
    }
    let _ = lib.sqlite3_close_v2(ox_db);
    unsafe { sqlite3_close_v2(orig_db); }
    let _ = map_ox_err;
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut work_dir = None;
    let mut results_dir = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--work-dir" => { i += 1; work_dir = args.get(i).map(PathBuf::from); }
            "--results-dir" => { i += 1; results_dir = args.get(i).map(PathBuf::from); }
            other => { eprintln!("unknown arg: {other}"); std::process::exit(2); }
        }
        i += 1;
    }
    let work_dir = work_dir.expect("--work-dir required");
    let results_dir = results_dir.expect("--results-dir required");
    fs::create_dir_all(&work_dir).unwrap();
    fs::create_dir_all(&results_dir).unwrap();

    let h = thread::Builder::new().stack_size(16 * 1024 * 1024).spawn(move || {
        let mut rep = Reporter::new(results_dir);
        suite_utf16(&work_dir, &mut rep);
        suite_callbacks(&work_dir, &mut rep);
        suite_blob_io(&mut rep);
        suite_serialize_oom_probes(&mut rep);
        suite_session(&mut rep);
        suite_math_edges(&mut rep);
        rep.flush();
        println!("api-diff: same={} diff={} panic={} saved={}", rep.pass, rep.diff, rep.panic_cnt, rep.saved);
    }).unwrap();
    h.join().unwrap();
}
