use std::collections::HashMap;
use std::env;
use std::ffi::{CStr, CString};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::os::raw::{c_char, c_int, c_void};
use std::panic::{catch_unwind, set_hook, AssertUnwindSafe};
use std::ptr;
use std::slice;
use std::sync::{Mutex, OnceLock};
use std::thread;

use ox_sqlite::{
    sqlite3, sqlite3_context, sqlite3_value, BackupStep, Datatype, DeserializeFlags, Error as OxError,
    FunctionFlags, Handle, Library, OpenFlags, ResultCode, SerializeFlags, Step, TextEncoding,
};

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
const SQLITE_INTEGER: c_int = 1;
const SQLITE_FLOAT: c_int = 2;
const SQLITE_TEXT: c_int = 3;
const SQLITE_BLOB: c_int = 4;
const SQLITE_NULL: c_int = 5;
const SQLITE_TRANSIENT: isize = -1;
const SQLITE_DESERIALIZE_FREEONCLOSE_C: u32 = 1;
const SQLITE_DESERIALIZE_RESIZEABLE_C: u32 = 2;

#[repr(C)]
struct CSqlite3 {
    _p: [u8; 0],
}
#[repr(C)]
struct CSqlite3Stmt {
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
struct CSqlite3Backup {
    _p: [u8; 0],
}

extern "C" {
    fn sqlite3_open_v2(f: *const c_char, db: *mut *mut CSqlite3, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close_v2(db: *mut CSqlite3) -> c_int;
    fn sqlite3_prepare_v2(
        db: *mut CSqlite3,
        sql: *const c_char,
        n: c_int,
        stmt: *mut *mut CSqlite3Stmt,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_step(stmt: *mut CSqlite3Stmt) -> c_int;
    fn sqlite3_finalize(stmt: *mut CSqlite3Stmt) -> c_int;
    fn sqlite3_bind_parameter_count(stmt: *mut CSqlite3Stmt) -> c_int;
    fn sqlite3_bind_parameter_name(stmt: *mut CSqlite3Stmt, idx: c_int) -> *const c_char;
    fn sqlite3_bind_null(stmt: *mut CSqlite3Stmt, idx: c_int) -> c_int;
    fn sqlite3_bind_int64(stmt: *mut CSqlite3Stmt, idx: c_int, v: i64) -> c_int;
    fn sqlite3_bind_double(stmt: *mut CSqlite3Stmt, idx: c_int, v: f64) -> c_int;
    fn sqlite3_bind_blob(stmt: *mut CSqlite3Stmt, idx: c_int, p: *const c_void, n: c_int, dtor: isize) -> c_int;
    fn sqlite3_bind_text(stmt: *mut CSqlite3Stmt, idx: c_int, p: *const c_char, n: c_int, dtor: isize) -> c_int;
    fn sqlite3_column_count(stmt: *mut CSqlite3Stmt) -> c_int;
    fn sqlite3_column_name(stmt: *mut CSqlite3Stmt, col: c_int) -> *const c_char;
    fn sqlite3_column_type(stmt: *mut CSqlite3Stmt, col: c_int) -> c_int;
    fn sqlite3_column_blob(stmt: *mut CSqlite3Stmt, col: c_int) -> *const c_void;
    fn sqlite3_column_text(stmt: *mut CSqlite3Stmt, col: c_int) -> *const u8;
    fn sqlite3_column_bytes(stmt: *mut CSqlite3Stmt, col: c_int) -> c_int;
    fn sqlite3_changes(db: *mut CSqlite3) -> c_int;
    fn sqlite3_total_changes(db: *mut CSqlite3) -> c_int;
    fn sqlite3_last_insert_rowid(db: *mut CSqlite3) -> i64;
    fn sqlite3_errcode(db: *mut CSqlite3) -> c_int;
    fn sqlite3_errmsg(db: *mut CSqlite3) -> *const c_char;
    fn sqlite3_errstr(code: c_int) -> *const c_char;
    fn sqlite3_complete(sql: *const c_char) -> c_int;
    fn sqlite3_busy_timeout(db: *mut CSqlite3, ms: c_int) -> c_int;
    fn sqlite3_libversion() -> *const c_char;
    fn sqlite3_enable_load_extension(db: *mut CSqlite3, onoff: c_int) -> c_int;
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
    fn sqlite3_create_collation_v2(
        db: *mut CSqlite3,
        name: *const c_char,
        enc: c_int,
        arg: *mut c_void,
        cmp: Option<extern "C" fn(*mut c_void, c_int, *const c_void, c_int, *const c_void) -> c_int>,
        destroy: Option<extern "C" fn(*mut c_void)>,
    ) -> c_int;
    fn sqlite3_set_authorizer(
        db: *mut CSqlite3,
        xauth: Option<
            extern "C" fn(*mut c_void, c_int, *const c_char, *const c_char, *const c_char, *const c_char) -> c_int,
        >,
        arg: *mut c_void,
    ) -> c_int;
    fn sqlite3_commit_hook(
        db: *mut CSqlite3,
        cb: Option<extern "C" fn(*mut c_void) -> c_int>,
        arg: *mut c_void,
    ) -> *mut c_void;
    fn sqlite3_rollback_hook(
        db: *mut CSqlite3,
        cb: Option<extern "C" fn(*mut c_void)>,
        arg: *mut c_void,
    ) -> *mut c_void;
    fn sqlite3_update_hook(
        db: *mut CSqlite3,
        cb: Option<extern "C" fn(*mut c_void, c_int, *const c_char, *const c_char, i64)>,
        arg: *mut c_void,
    ) -> *mut c_void;
    fn sqlite3_wal_hook(
        db: *mut CSqlite3,
        cb: Option<extern "C" fn(*mut c_void, *mut CSqlite3, *const c_char, c_int) -> c_int>,
        arg: *mut c_void,
    ) -> *mut c_void;
    fn sqlite3_progress_handler(
        db: *mut CSqlite3,
        nops: c_int,
        cb: Option<extern "C" fn(*mut c_void) -> c_int>,
        arg: *mut c_void,
    );
    fn sqlite3_user_data(ctx: *mut CSqlite3Context) -> *mut c_void;
    fn sqlite3_value_type(v: *mut CSqlite3Value) -> c_int;
    fn sqlite3_value_int64(v: *mut CSqlite3Value) -> i64;
    fn sqlite3_value_blob(v: *mut CSqlite3Value) -> *const c_void;
    fn sqlite3_value_text(v: *mut CSqlite3Value) -> *const u8;
    fn sqlite3_value_bytes(v: *mut CSqlite3Value) -> c_int;
    fn sqlite3_result_null(ctx: *mut CSqlite3Context);
    fn sqlite3_result_int64(ctx: *mut CSqlite3Context, v: i64);
    fn sqlite3_result_double(ctx: *mut CSqlite3Context, v: f64);
    fn sqlite3_result_blob(ctx: *mut CSqlite3Context, p: *const c_void, n: c_int, dtor: isize);
    fn sqlite3_result_text(ctx: *mut CSqlite3Context, s: *const c_char, n: c_int, dtor: isize);
    fn sqlite3_result_error(ctx: *mut CSqlite3Context, s: *const c_char, n: c_int);
    fn sqlite3_backup_init(
        dst: *mut CSqlite3,
        z_dst: *const c_char,
        src: *mut CSqlite3,
        z_src: *const c_char,
    ) -> *mut CSqlite3Backup;
    fn sqlite3_backup_step(bk: *mut CSqlite3Backup, n_page: c_int) -> c_int;
    fn sqlite3_backup_finish(bk: *mut CSqlite3Backup) -> c_int;
    fn sqlite3_serialize(db: *mut CSqlite3, z_schema: *const c_char, sz: *mut i64, flags: u32) -> *mut u8;
    fn sqlite3_deserialize(
        db: *mut CSqlite3,
        z_schema: *const c_char,
        data: *mut u8,
        sz_db: i64,
        sz_buf: i64,
        flags: u32,
    ) -> c_int;
    fn sqlite3_malloc64(n: u64) -> *mut c_void;
    fn sqlite3_free(p: *mut c_void);
}

struct PipeIo {
    reader: BufReader<io::Stdin>,
    writer: BufWriter<io::Stdout>,
}

static PIPE: OnceLock<Mutex<PipeIo>> = OnceLock::new();

fn pipe_init() {
    let _ = PIPE.set(Mutex::new(PipeIo {
        reader: BufReader::new(io::stdin()),
        writer: BufWriter::new(io::stdout()),
    }));
}

fn pipe_send(line: &str) {
    let io = PIPE.get().expect("pipe init");
    let mut g = io.lock().unwrap();
    let _ = g.writer.write_all(line.as_bytes());
    let _ = g.writer.write_all(b"\n");
    let _ = g.writer.flush();
}

fn pipe_recv() -> Option<String> {
    let io = PIPE.get().expect("pipe init");
    let mut g = io.lock().unwrap();
    let mut line = String::new();
    match g.reader.read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => {
            while line.ends_with('\n') || line.ends_with('\r') {
                line.pop();
            }
            Some(line)
        }
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(2 + bytes.len() * 2);
    out.push_str("H:");
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_val(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

fn hex_decode(tok: &str) -> Vec<u8> {
    let s = tok.strip_prefix("H:").unwrap_or(tok);
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len() / 2);
    let mut i = 0;
    while i + 1 < b.len() {
        out.push((hex_val(b[i]) << 4) | hex_val(b[i + 1]));
        i += 2;
    }
    out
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

fn send_err(code: i32, msg: &[u8]) {
    pipe_send(&format!("ERR {code} {}", hex_encode(msg)));
}

fn send_panic(msg: &str) {
    pipe_send(&format!("PANIC {}", hex_encode(msg.as_bytes())));
}

fn parse_i64_bytes(b: &[u8]) -> i64 {
    String::from_utf8_lossy(b).trim().parse::<i64>().unwrap_or(0)
}

fn parse_f64_bytes(b: &[u8]) -> f64 {
    String::from_utf8_lossy(b).trim().parse::<f64>().unwrap_or(0.0)
}

fn cstr_bytes(p: *const c_char) -> Vec<u8> {
    if p.is_null() {
        Vec::new()
    } else {
        unsafe { CStr::from_ptr(p).to_bytes().to_vec() }
    }
}

// ---------- Original SQLite C callbacks ----------

extern "C" fn c_udf_cb(ctx: *mut CSqlite3Context, argc: c_int, argv: *mut *mut CSqlite3Value) {
    let cb_id = unsafe { sqlite3_user_data(ctx) } as usize;
    let n = argc.max(0) as usize;
    let mut msg = format!("CB_FUNC {cb_id} {n}");
    for i in 0..n {
        let v = unsafe { *argv.add(i) };
        let ty = unsafe { sqlite3_value_type(v) };
        match ty {
            SQLITE_NULL => {
                msg.push_str(" N H:");
            }
            SQLITE_INTEGER => {
                let iv = unsafe { sqlite3_value_int64(v) };
                msg.push_str(&format!(" I {}", hex_encode(iv.to_string().as_bytes())));
            }
            SQLITE_FLOAT => {
                let p = unsafe { sqlite3_value_text(v) };
                let len = unsafe { sqlite3_value_bytes(v) }.max(0) as usize;
                let b = if p.is_null() || len == 0 { &[] } else { unsafe { slice::from_raw_parts(p, len) } };
                msg.push_str(&format!(" F {}", hex_encode(b)));
            }
            SQLITE_BLOB => {
                let p = unsafe { sqlite3_value_blob(v) } as *const u8;
                let len = unsafe { sqlite3_value_bytes(v) }.max(0) as usize;
                let b = if p.is_null() || len == 0 { &[] } else { unsafe { slice::from_raw_parts(p, len) } };
                msg.push_str(&format!(" B {}", hex_encode(b)));
            }
            _ => {
                let p = unsafe { sqlite3_value_text(v) };
                let len = unsafe { sqlite3_value_bytes(v) }.max(0) as usize;
                let b = if p.is_null() || len == 0 { &[] } else { unsafe { slice::from_raw_parts(p, len) } };
                msg.push_str(&format!(" T {}", hex_encode(b)));
            }
        }
    }
    pipe_send(&msg);
    let Some(resp) = pipe_recv() else {
        unsafe { sqlite3_result_null(ctx); }
        return;
    };
    let parts: Vec<&str> = resp.split_whitespace().collect();
    let tag = parts.get(1).copied().unwrap_or("N");
    let data = parts.get(2).map(|t| hex_decode(t)).unwrap_or_default();
    unsafe {
        match tag {
            "I" => sqlite3_result_int64(ctx, parse_i64_bytes(&data)),
            "F" => sqlite3_result_double(ctx, parse_f64_bytes(&data)),
            "B" => sqlite3_result_blob(ctx, data.as_ptr() as *const c_void, data.len() as c_int, SQLITE_TRANSIENT),
            "T" => sqlite3_result_text(ctx, data.as_ptr() as *const c_char, data.len() as c_int, SQLITE_TRANSIENT),
            "E" => sqlite3_result_error(ctx, data.as_ptr() as *const c_char, data.len() as c_int),
            _ => sqlite3_result_null(ctx),
        }
    }
}

extern "C" fn c_coll_cb(arg: *mut c_void, na: c_int, pa: *const c_void, nb: c_int, pb: *const c_void) -> c_int {
    let cb_id = arg as usize;
    let a = if pa.is_null() || na <= 0 { &[] } else { unsafe { slice::from_raw_parts(pa as *const u8, na as usize) } };
    let b = if pb.is_null() || nb <= 0 { &[] } else { unsafe { slice::from_raw_parts(pb as *const u8, nb as usize) } };
    pipe_send(&format!("CB_COLL {cb_id} {} {}", hex_encode(a), hex_encode(b)));
    pipe_recv()
        .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<c_int>().ok()))
        .unwrap_or(0)
}

extern "C" fn c_auth_cb(
    arg: *mut c_void,
    code: c_int,
    a1: *const c_char,
    a2: *const c_char,
    a3: *const c_char,
    a4: *const c_char,
) -> c_int {
    let cb_id = arg as usize;
    pipe_send(&format!(
        "CB_AUTH {cb_id} {code} {} {} {} {}",
        hex_encode(&cstr_bytes(a1)),
        hex_encode(&cstr_bytes(a2)),
        hex_encode(&cstr_bytes(a3)),
        hex_encode(&cstr_bytes(a4)),
    ));
    pipe_recv()
        .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<c_int>().ok()))
        .unwrap_or(0)
}

extern "C" fn c_int_cb(arg: *mut c_void) -> c_int {
    let cb_id = arg as usize;
    pipe_send(&format!("CB_INT {cb_id}"));
    pipe_recv()
        .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<c_int>().ok()))
        .unwrap_or(0)
}

extern "C" fn c_void_cb(arg: *mut c_void) {
    let cb_id = arg as usize;
    pipe_send(&format!("CB_VOID {cb_id}"));
    let _ = pipe_recv();
}

extern "C" fn c_upd_cb(arg: *mut c_void, op: c_int, zdb: *const c_char, ztbl: *const c_char, rowid: i64) {
    let cb_id = arg as usize;
    pipe_send(&format!(
        "CB_UPD {cb_id} {op} {} {} {rowid}",
        hex_encode(&cstr_bytes(zdb)),
        hex_encode(&cstr_bytes(ztbl)),
    ));
    let _ = pipe_recv();
}

extern "C" fn c_wal_cb(arg: *mut c_void, _db: *mut CSqlite3, zdb: *const c_char, pages: c_int) -> c_int {
    let cb_id = arg as usize;
    pipe_send(&format!("CB_WAL {cb_id} {} {pages}", hex_encode(&cstr_bytes(zdb))));
    pipe_recv()
        .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<c_int>().ok()))
        .unwrap_or(0)
}

// ---------- Orig Engine ----------

struct OrigState {
    dbs: HashMap<u64, *mut CSqlite3>,
}

impl OrigState {
    fn new() -> Self {
        Self { dbs: HashMap::new() }
    }

    fn err_msg(db: *mut CSqlite3, code: c_int) -> Vec<u8> {
        let p = unsafe { sqlite3_errmsg(db) };
        if !p.is_null() {
            unsafe { CStr::from_ptr(p).to_bytes().to_vec() }
        } else {
            let ep = unsafe { sqlite3_errstr(code) };
            cstr_bytes(ep)
        }
    }

    fn dispatch(&mut self, line: &str) -> bool {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.is_empty() {
            return true;
        }
        match p[0] {
            "QUIT" => {
                for (_, db) in self.dbs.drain() {
                    unsafe { sqlite3_close_v2(db); }
                }
                pipe_send("OK");
                return false;
            }
            "OPEN" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let path = hex_decode(p[2]);
                let flags: c_int = p[3].parse().unwrap_or(6);
                let Ok(cpath) = CString::new(path) else {
                    send_err(14, b"embedded NUL in path");
                    return true;
                };
                let mut db: *mut CSqlite3 = ptr::null_mut();
                let rc = unsafe { sqlite3_open_v2(cpath.as_ptr(), &mut db, flags, ptr::null()) };
                if rc != SQLITE_OK {
                    let msg = if !db.is_null() {
                        let m = Self::err_msg(db, rc);
                        unsafe { sqlite3_close_v2(db); }
                        m
                    } else {
                        cstr_bytes(unsafe { sqlite3_errstr(rc) })
                    };
                    send_err(rc, &msg);
                } else {
                    if let Some(old) = self.dbs.insert(id, db) {
                        unsafe { sqlite3_close_v2(old); }
                    }
                    pipe_send("OK");
                }
            }
            "CLOSE" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                if let Some(db) = self.dbs.remove(&id) {
                    let rc = unsafe { sqlite3_close_v2(db) };
                    if rc == SQLITE_OK {
                        pipe_send("OK");
                    } else {
                        send_err(rc, &cstr_bytes(unsafe { sqlite3_errstr(rc) }));
                    }
                } else {
                    pipe_send("OK");
                }
            }
            "EVAL" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let has_body = p[2] == "1";
                let sql = hex_decode(p[3]);
                let Some(&db) = self.dbs.get(&id) else {
                    send_err(21, b"bad db handle");
                    return true;
                };
                self.do_eval(db, has_body, &sql);
            }
            "CHANGES" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let v = self.dbs.get(&id).map(|&db| unsafe { sqlite3_changes(db) }).unwrap_or(0);
                pipe_send(&format!("VAL {v}"));
            }
            "TOTAL_CHANGES" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let v = self.dbs.get(&id).map(|&db| unsafe { sqlite3_total_changes(db) }).unwrap_or(0);
                pipe_send(&format!("VAL {v}"));
            }
            "LAST_ROWID" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let v = self.dbs.get(&id).map(|&db| unsafe { sqlite3_last_insert_rowid(db) }).unwrap_or(0);
                pipe_send(&format!("VAL {v}"));
            }
            "ERRORCODE" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let v = self.dbs.get(&id).map(|&db| unsafe { sqlite3_errcode(db) }).unwrap_or(0);
                pipe_send(&format!("VAL {v}"));
            }
            "ERRMSG" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let m = self
                    .dbs
                    .get(&id)
                    .map(|&db| cstr_bytes(unsafe { sqlite3_errmsg(db) }))
                    .unwrap_or_default();
                pipe_send(&format!("VAL {}", hex_encode(&m)));
            }
            "COMPLETE" => {
                let sql = hex_decode(p[1]);
                let v = match CString::new(sql) {
                    Ok(cs) => unsafe { sqlite3_complete(cs.as_ptr()) },
                    Err(_) => 0,
                };
                pipe_send(&format!("VAL {v}"));
            }
            "TIMEOUT" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let ms: c_int = p[2].parse().unwrap_or(0);
                if let Some(&db) = self.dbs.get(&id) {
                    let rc = unsafe { sqlite3_busy_timeout(db, ms) };
                    if rc == SQLITE_OK { pipe_send("OK"); } else { send_err(rc, &Self::err_msg(db, rc)); }
                } else {
                    send_err(21, b"bad db handle");
                }
            }
            "VERSION" => {
                let v = cstr_bytes(unsafe { sqlite3_libversion() });
                pipe_send(&format!("VAL {}", hex_encode(&v)));
            }
            "ENABLE_LOAD_EXT" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let on: c_int = p[2].parse().unwrap_or(0);
                if let Some(&db) = self.dbs.get(&id) {
                    let rc = unsafe { sqlite3_enable_load_extension(db, on) };
                    if rc == SQLITE_OK { pipe_send("OK"); } else { send_err(rc, &Self::err_msg(db, rc)); }
                } else {
                    send_err(21, b"bad db handle");
                }
            }
            "REG_FUNC" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let name = hex_decode(p[2]);
                let narg: c_int = p[3].parse().unwrap_or(-1);
                let flags: c_int = p[4].parse().unwrap_or(1);
                let cb_id: usize = p[5].parse().unwrap_or(0);
                let Some(&db) = self.dbs.get(&id) else { send_err(21, b"bad db handle"); return true; };
                let Ok(cname) = CString::new(name) else { send_err(1, b"bad func name"); return true; };
                let rc = unsafe {
                    sqlite3_create_function_v2(
                        db,
                        cname.as_ptr(),
                        narg,
                        flags,
                        cb_id as *mut c_void,
                        Some(c_udf_cb),
                        None,
                        None,
                        None,
                    )
                };
                if rc == SQLITE_OK { pipe_send("OK"); } else { send_err(rc, &Self::err_msg(db, rc)); }
            }
            "REG_COLLATE" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let name = hex_decode(p[2]);
                let cb_id: usize = p[3].parse().unwrap_or(0);
                let Some(&db) = self.dbs.get(&id) else { send_err(21, b"bad db handle"); return true; };
                let Ok(cname) = CString::new(name) else { send_err(1, b"bad collation name"); return true; };
                let rc = unsafe {
                    sqlite3_create_collation_v2(db, cname.as_ptr(), 1, cb_id as *mut c_void, Some(c_coll_cb), None)
                };
                if rc == SQLITE_OK { pipe_send("OK"); } else { send_err(rc, &Self::err_msg(db, rc)); }
            }
            "REG_AUTH" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let cb_id: usize = p[2].parse().unwrap_or(0);
                let Some(&db) = self.dbs.get(&id) else { send_err(21, b"bad db handle"); return true; };
                let rc = if cb_id == 0 {
                    unsafe { sqlite3_set_authorizer(db, None, ptr::null_mut()) }
                } else {
                    unsafe { sqlite3_set_authorizer(db, Some(c_auth_cb), cb_id as *mut c_void) }
                };
                if rc == SQLITE_OK { pipe_send("OK"); } else { send_err(rc, &Self::err_msg(db, rc)); }
            }
            "REG_COMMIT" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let cb_id: usize = p[2].parse().unwrap_or(0);
                if let Some(&db) = self.dbs.get(&id) {
                    if cb_id == 0 {
                        unsafe { sqlite3_commit_hook(db, None, ptr::null_mut()); }
                    } else {
                        unsafe { sqlite3_commit_hook(db, Some(c_int_cb), cb_id as *mut c_void); }
                    }
                }
                pipe_send("OK");
            }
            "REG_ROLLBACK" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let cb_id: usize = p[2].parse().unwrap_or(0);
                if let Some(&db) = self.dbs.get(&id) {
                    if cb_id == 0 {
                        unsafe { sqlite3_rollback_hook(db, None, ptr::null_mut()); }
                    } else {
                        unsafe { sqlite3_rollback_hook(db, Some(c_void_cb), cb_id as *mut c_void); }
                    }
                }
                pipe_send("OK");
            }
            "REG_UPDATE" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let cb_id: usize = p[2].parse().unwrap_or(0);
                if let Some(&db) = self.dbs.get(&id) {
                    if cb_id == 0 {
                        unsafe { sqlite3_update_hook(db, None, ptr::null_mut()); }
                    } else {
                        unsafe { sqlite3_update_hook(db, Some(c_upd_cb), cb_id as *mut c_void); }
                    }
                }
                pipe_send("OK");
            }
            "REG_WAL" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let cb_id: usize = p[2].parse().unwrap_or(0);
                if let Some(&db) = self.dbs.get(&id) {
                    if cb_id == 0 {
                        unsafe { sqlite3_wal_hook(db, None, ptr::null_mut()); }
                    } else {
                        unsafe { sqlite3_wal_hook(db, Some(c_wal_cb), cb_id as *mut c_void); }
                    }
                }
                pipe_send("OK");
            }
            "REG_PROGRESS" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let nops: c_int = p[2].parse().unwrap_or(0);
                let cb_id: usize = p[3].parse().unwrap_or(0);
                if let Some(&db) = self.dbs.get(&id) {
                    if cb_id == 0 || nops <= 0 {
                        unsafe { sqlite3_progress_handler(db, 0, None, ptr::null_mut()); }
                    } else {
                        unsafe { sqlite3_progress_handler(db, nops, Some(c_int_cb), cb_id as *mut c_void); }
                    }
                }
                pipe_send("OK");
            }
            "BACKUP" => {
                let dst_id: u64 = p[1].parse().unwrap_or(0);
                let dst_db_name = hex_decode(p[2]);
                let src_id: u64 = p[3].parse().unwrap_or(0);
                let src_db_name = hex_decode(p[4]);
                let (Some(&dst), Some(&src)) = (self.dbs.get(&dst_id), self.dbs.get(&src_id)) else {
                    send_err(21, b"bad db handle");
                    return true;
                };
                let (Ok(cdst), Ok(csrc)) = (CString::new(dst_db_name), CString::new(src_db_name)) else {
                    send_err(1, b"bad db name");
                    return true;
                };
                let bk = unsafe { sqlite3_backup_init(dst, cdst.as_ptr(), src, csrc.as_ptr()) };
                if bk.is_null() {
                    let rc = unsafe { sqlite3_errcode(dst) };
                    send_err(rc, &Self::err_msg(dst, rc));
                } else {
                    let _ = unsafe { sqlite3_backup_step(bk, -1) };
                    let frc = unsafe { sqlite3_backup_finish(bk) };
                    if frc == SQLITE_OK { pipe_send("OK"); } else { send_err(frc, &Self::err_msg(dst, frc)); }
                }
            }
            "SERIALIZE" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let zdb = hex_decode(p[2]);
                let Some(&db) = self.dbs.get(&id) else { send_err(21, b"bad db handle"); return true; };
                let Ok(czdb) = CString::new(zdb) else { send_err(1, b"bad schema name"); return true; };
                let mut sz: i64 = 0;
                let ptr = unsafe { sqlite3_serialize(db, czdb.as_ptr(), &mut sz, 0) };
                if ptr.is_null() || sz < 0 {
                    pipe_send("VAL H:");
                } else {
                    let bytes = unsafe { slice::from_raw_parts(ptr, sz as usize) };
                    pipe_send(&format!("VAL {}", hex_encode(bytes)));
                    unsafe { sqlite3_free(ptr as *mut c_void); }
                }
            }
            "DESERIALIZE" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let zdb = hex_decode(p[2]);
                let data = hex_decode(p[3]);
                let flags: u32 = p[4].parse().unwrap_or(SQLITE_DESERIALIZE_FREEONCLOSE_C | SQLITE_DESERIALIZE_RESIZEABLE_C);
                let Some(&db) = self.dbs.get(&id) else { send_err(21, b"bad db handle"); return true; };
                let Ok(czdb) = CString::new(zdb) else { send_err(1, b"bad schema name"); return true; };
                let alloc_sz = data.len().max(1) as u64;
                let mem = unsafe { sqlite3_malloc64(alloc_sz) } as *mut u8;
                if mem.is_null() {
                    send_err(7, b"out of memory");
                    return true;
                }
                if !data.is_empty() {
                    unsafe { ptr::copy_nonoverlapping(data.as_ptr(), mem, data.len()); }
                }
                let rc = unsafe {
                    sqlite3_deserialize(
                        db,
                        czdb.as_ptr(),
                        mem,
                        data.len() as i64,
                        data.len() as i64,
                        flags,
                    )
                };
                if rc == SQLITE_OK { pipe_send("OK"); } else { send_err(rc, &Self::err_msg(db, rc)); }
            }
            other => {
                send_err(1, format!("unknown cmd {other}").as_bytes());
            }
        }
        true
    }

    fn do_eval(&mut self, db: *mut CSqlite3, has_body: bool, sql: &[u8]) {
        let mut rest = sql;
        while !rest.is_empty() && !rest.iter().all(|b| b.is_ascii_whitespace()) {
            let mut stmt: *mut CSqlite3Stmt = ptr::null_mut();
            let mut tail: *const c_char = ptr::null();
            let rc = unsafe {
                sqlite3_prepare_v2(db, rest.as_ptr() as *const c_char, rest.len() as c_int, &mut stmt, &mut tail)
            };
            if rc != SQLITE_OK {
                let m = Self::err_msg(db, rc);
                if !stmt.is_null() {
                    unsafe { sqlite3_finalize(stmt); }
                }
                send_err(rc, &m);
                return;
            }
            if !stmt.is_null() {
                let nparams = unsafe { sqlite3_bind_parameter_count(stmt) }.max(0);
                if nparams > 0 {
                    let mut bmsg = format!("BIND {nparams}");
                    for i in 1..=nparams {
                        let np = unsafe { sqlite3_bind_parameter_name(stmt, i) };
                        let nb = cstr_bytes(np);
                        bmsg.push(' ');
                        bmsg.push_str(&hex_encode(&nb));
                    }
                    pipe_send(&bmsg);
                    let Some(resp) = pipe_recv() else {
                        unsafe { sqlite3_finalize(stmt); }
                        return;
                    };
                    let parts: Vec<&str> = resp.split_whitespace().collect();
                    for i in 0..nparams as usize {
                        let idx = (i + 1) as c_int;
                        let tag = parts.get(1 + i * 2).copied().unwrap_or("N");
                        let val = parts.get(2 + i * 2).map(|t| hex_decode(t)).unwrap_or_default();
                        let brc = unsafe {
                            match tag {
                                "I" => sqlite3_bind_int64(stmt, idx, parse_i64_bytes(&val)),
                                "F" => sqlite3_bind_double(stmt, idx, parse_f64_bytes(&val)),
                                "B" => sqlite3_bind_blob(stmt, idx, val.as_ptr() as *const c_void, val.len() as c_int, SQLITE_TRANSIENT),
                                "T" => sqlite3_bind_text(stmt, idx, val.as_ptr() as *const c_char, val.len() as c_int, SQLITE_TRANSIENT),
                                _ => sqlite3_bind_null(stmt, idx),
                            }
                        };
                        if brc != SQLITE_OK {
                            let m = Self::err_msg(db, brc);
                            unsafe { sqlite3_finalize(stmt); }
                            send_err(brc, &m);
                            return;
                        }
                    }
                }
                let nc = unsafe { sqlite3_column_count(stmt) }.max(0) as usize;
                let mut col_names = Vec::with_capacity(nc);
                for c in 0..nc {
                    col_names.push(hex_encode(&cstr_bytes(unsafe { sqlite3_column_name(stmt, c as c_int) })));
                }
                let mut err: Option<(c_int, Vec<u8>)> = None;
                let mut stop_eval = false;
                loop {
                    let s = unsafe { sqlite3_step(stmt) };
                    match s {
                        SQLITE_ROW => {
                            let mut rmsg = format!("ROW {nc}");
                            for c in 0..nc {
                                rmsg.push(' ');
                                rmsg.push_str(&col_names[c]);
                                let ty = unsafe { sqlite3_column_type(stmt, c as c_int) };
                                match ty {
                                    SQLITE_NULL => rmsg.push_str(" N H:"),
                                    SQLITE_BLOB => {
                                        let p = unsafe { sqlite3_column_blob(stmt, c as c_int) } as *const u8;
                                        let n = unsafe { sqlite3_column_bytes(stmt, c as c_int) }.max(0) as usize;
                                        let b = if p.is_null() || n == 0 { &[] } else { unsafe { slice::from_raw_parts(p, n) } };
                                        rmsg.push_str(&format!(" B {}", hex_encode(b)));
                                    }
                                    _ => {
                                        let p = unsafe { sqlite3_column_text(stmt, c as c_int) };
                                        let n = unsafe { sqlite3_column_bytes(stmt, c as c_int) }.max(0) as usize;
                                        let b = if p.is_null() || n == 0 { &[] } else { unsafe { slice::from_raw_parts(p, n) } };
                                        rmsg.push_str(&format!(" T {}", hex_encode(b)));
                                    }
                                }
                            }
                            pipe_send(&rmsg);
                            if has_body {
                                loop {
                                    let Some(cmd) = pipe_recv() else {
                                        unsafe { sqlite3_finalize(stmt); }
                                        return;
                                    };
                                    match cmd.as_str() {
                                        "NEXT" => break,
                                        "BREAK" | "STOP_ERR" => {
                                            stop_eval = true;
                                            break;
                                        }
                                        "QUIT" => {
                                            unsafe { sqlite3_finalize(stmt); }
                                            self.dispatch("QUIT");
                                            return;
                                        }
                                        _ => {
                                            let _ = self.dispatch(&cmd);
                                        }
                                    }
                                }
                                if stop_eval {
                                    break;
                                }
                            }
                        }
                        SQLITE_DONE => break,
                        _ => {
                            err = Some((s, Self::err_msg(db, s)));
                            break;
                        }
                    }
                }
                let frc = unsafe { sqlite3_finalize(stmt) };
                if stop_eval {
                    pipe_send("DONE");
                    return;
                }
                if let Some((code, m)) = err {
                    send_err(code, &m);
                    return;
                }
                if frc != SQLITE_OK {
                    send_err(frc, &Self::err_msg(db, frc));
                    return;
                }
            }
            let off = if tail.is_null() {
                rest.len()
            } else {
                (tail as usize).saturating_sub(rest.as_ptr() as usize).min(rest.len())
            };
            if off == 0 {
                break;
            }
            rest = &rest[off..];
        }
        pipe_send("DONE");
    }
}

// ---------- ox-sqlite Engine ----------

struct OxState {
    lib: Library<'static>,
    dbs: HashMap<u64, Handle<sqlite3>>,
}

impl OxState {
    fn new() -> Self {
        Self {
            lib: Library::new(),
            dbs: HashMap::new(),
        }
    }

    fn ox_err(&mut self, e: OxError) -> (i32, Vec<u8>) {
        let m = match e.message {
            Some(s) => s.into_bytes(),
            None => self
                .lib
                .sqlite3_errstr(ResultCode(e.code))
                .map(|c| c.to_bytes().to_vec())
                .unwrap_or_default(),
        };
        (e.code, m)
    }

    fn dispatch(&mut self, line: &str) -> bool {
        let res = catch_unwind(AssertUnwindSafe(|| self.dispatch_inner(line)));
        match res {
            Ok(cont) => cont,
            Err(p) => {
                send_panic(&fmt_panic(p));
                false
            }
        }
    }

    fn dispatch_inner(&mut self, line: &str) -> bool {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.is_empty() {
            return true;
        }
        match p[0] {
            "QUIT" => {
                let handles: Vec<Handle<sqlite3>> = self.dbs.drain().map(|(_, h)| h).collect();
                for db in handles {
                    let _ = self.lib.sqlite3_close_v2(db);
                }
                pipe_send("OK");
                return false;
            }
            "OPEN" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let path = hex_decode(p[2]);
                let flags: i32 = p[3].parse().unwrap_or(6);
                let path_s = String::from_utf8_lossy(&path).into_owned();
                match self.lib.sqlite3_open_v2(path_s.as_str(), OpenFlags(flags), None) {
                    Ok(db) => {
                        if let Some(old) = self.dbs.insert(id, db) {
                            let _ = self.lib.sqlite3_close_v2(old);
                        }
                        pipe_send("OK");
                    }
                    Err(e) => {
                        let (c, m) = self.ox_err(e);
                        send_err(c, &m);
                    }
                }
            }
            "CLOSE" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                if let Some(db) = self.dbs.remove(&id) {
                    match self.lib.sqlite3_close_v2(db) {
                        Ok(()) => pipe_send("OK"),
                        Err(e) => {
                            let (c, m) = self.ox_err(e);
                            send_err(c, &m);
                        }
                    }
                } else {
                    pipe_send("OK");
                }
            }
            "EVAL" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let has_body = p[2] == "1";
                let sql = hex_decode(p[3]);
                let Some(&db) = self.dbs.get(&id) else {
                    send_err(21, b"bad db handle");
                    return true;
                };
                self.do_eval(db, has_body, &sql);
            }
            "CHANGES" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let v = self.dbs.get(&id).map(|&db| self.lib.sqlite3_changes(db)).unwrap_or(0);
                pipe_send(&format!("VAL {v}"));
            }
            "TOTAL_CHANGES" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let v = self.dbs.get(&id).map(|&db| self.lib.sqlite3_total_changes(db)).unwrap_or(0);
                pipe_send(&format!("VAL {v}"));
            }
            "LAST_ROWID" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let v = self.dbs.get(&id).map(|&db| self.lib.sqlite3_last_insert_rowid(db)).unwrap_or(0);
                pipe_send(&format!("VAL {v}"));
            }
            "ERRORCODE" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let v = self.dbs.get(&id).map(|&db| self.lib.sqlite3_errcode(db).0).unwrap_or(0);
                pipe_send(&format!("VAL {v}"));
            }
            "ERRMSG" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let m = self
                    .dbs
                    .get(&id)
                    .and_then(|&db| self.lib.sqlite3_errmsg(db).map(|c| c.to_bytes().to_vec()))
                    .unwrap_or_default();
                pipe_send(&format!("VAL {}", hex_encode(&m)));
            }
            "COMPLETE" => {
                let sql = hex_decode(p[1]);
                let v = if sql.contains(&0) {
                    0
                } else {
                    match std::str::from_utf8(&sql) {
                        Ok(s) => self.lib.sqlite3_complete(s),
                        Err(_) => 0,
                    }
                };
                pipe_send(&format!("VAL {v}"));
            }
            "TIMEOUT" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let ms: i32 = p[2].parse().unwrap_or(0);
                let Some(&db) = self.dbs.get(&id) else { send_err(21, b"bad db handle"); return true; };
                match self.lib.sqlite3_busy_timeout(db, ms) {
                    Ok(()) => pipe_send("OK"),
                    Err(e) => { let (c, m) = self.ox_err(e); send_err(c, &m); }
                }
            }
            "VERSION" => {
                let v = self.lib.sqlite3_libversion().map(|c| c.to_bytes().to_vec()).unwrap_or_default();
                pipe_send(&format!("VAL {}", hex_encode(&v)));
            }
            "ENABLE_LOAD_EXT" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let on: i32 = p[2].parse().unwrap_or(0);
                let Some(&db) = self.dbs.get(&id) else { send_err(21, b"bad db handle"); return true; };
                match self.lib.sqlite3_enable_load_extension(db, on) {
                    Ok(()) => pipe_send("OK"),
                    Err(e) => { let (c, m) = self.ox_err(e); send_err(c, &m); }
                }
            }
            "REG_FUNC" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let name = String::from_utf8_lossy(&hex_decode(p[2])).into_owned();
                let narg: i32 = p[3].parse().unwrap_or(-1);
                let flags: i32 = p[4].parse().unwrap_or(1);
                let cb_id: usize = p[5].parse().unwrap_or(0);
                let Some(&db) = self.dbs.get(&id) else { send_err(21, b"bad db handle"); return true; };
                let r = self.lib.sqlite3_create_function_v2(
                    db,
                    name.as_str(),
                    narg,
                    FunctionFlags(flags),
                    Some(Box::new(move |l, ctx_opt, args| {
                        let Some(ctx) = ctx_opt else { return };
                        let mut msg = format!("CB_FUNC {cb_id} {}", args.len());
                        for &a in args {
                            let dt = l.sqlite3_value_type(a);
                            if dt == Datatype::SQLITE_NULL {
                                msg.push_str(" N H:");
                            } else if dt == Datatype::SQLITE_INTEGER {
                                let iv = l.sqlite3_value_int64(a);
                                msg.push_str(&format!(" I {}", hex_encode(iv.to_string().as_bytes())));
                            } else if dt == Datatype::SQLITE_FLOAT {
                                let _ = l.sqlite3_value_text(a);
                                let b = l.sqlite3_value_blob(a).unwrap_or(&[]);
                                msg.push_str(&format!(" F {}", hex_encode(b)));
                            } else if dt == Datatype::SQLITE_BLOB {
                                let b = l.sqlite3_value_blob(a).unwrap_or(&[]);
                                msg.push_str(&format!(" B {}", hex_encode(b)));
                            } else {
                                let _ = l.sqlite3_value_text(a);
                                let b = l.sqlite3_value_blob(a).unwrap_or(&[]);
                                msg.push_str(&format!(" T {}", hex_encode(b)));
                            }
                        }
                        pipe_send(&msg);
                        let Some(resp) = pipe_recv() else {
                            l.sqlite3_result_null(ctx);
                            return;
                        };
                        let parts: Vec<&str> = resp.split_whitespace().collect();
                        let tag = parts.get(1).copied().unwrap_or("N");
                        let data = parts.get(2).map(|t| hex_decode(t)).unwrap_or_default();
                        match tag {
                            "I" => l.sqlite3_result_int64(ctx, parse_i64_bytes(&data)),
                            "F" => l.sqlite3_result_double(ctx, parse_f64_bytes(&data)),
                            "B" => l.sqlite3_result_blob(ctx, Some(&data)),
                            "T" => l.sqlite3_result_text(ctx, Some(&data)),
                            "E" => l.sqlite3_result_error(ctx, Some(&data)),
                            _ => l.sqlite3_result_null(ctx),
                        }
                    })),
                    None,
                    None,
                );
                match r {
                    Ok(()) => pipe_send("OK"),
                    Err(e) => { let (c, m) = self.ox_err(e); send_err(c, &m); }
                }
            }
            "REG_COLLATE" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let name = String::from_utf8_lossy(&hex_decode(p[2])).into_owned();
                let cb_id: usize = p[3].parse().unwrap_or(0);
                let Some(&db) = self.dbs.get(&id) else { send_err(21, b"bad db handle"); return true; };
                let r = self.lib.sqlite3_create_collation_v2(
                    db,
                    name.as_str(),
                    TextEncoding::SQLITE_UTF8,
                    Some(Box::new(move |_l, a, b| {
                        pipe_send(&format!("CB_COLL {cb_id} {} {}", hex_encode(a), hex_encode(b)));
                        pipe_recv()
                            .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<i32>().ok()))
                            .unwrap_or(0)
                    })),
                );
                match r {
                    Ok(()) => pipe_send("OK"),
                    Err(e) => { let (c, m) = self.ox_err(e); send_err(c, &m); }
                }
            }
            "REG_AUTH" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let cb_id: usize = p[2].parse().unwrap_or(0);
                let Some(&db) = self.dbs.get(&id) else { send_err(21, b"bad db handle"); return true; };
                let r = if cb_id == 0 {
                    self.lib.sqlite3_set_authorizer(db, None)
                } else {
                    self.lib.sqlite3_set_authorizer(
                        db,
                        Some(Box::new(move |_l, code, a1, a2, a3, a4| {
                            pipe_send(&format!(
                                "CB_AUTH {cb_id} {code} {} {} {} {}",
                                hex_encode(a1.map(|c| c.to_bytes()).unwrap_or(&[])),
                                hex_encode(a2.map(|c| c.to_bytes()).unwrap_or(&[])),
                                hex_encode(a3.map(|c| c.to_bytes()).unwrap_or(&[])),
                                hex_encode(a4.map(|c| c.to_bytes()).unwrap_or(&[])),
                            ));
                            pipe_recv()
                                .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<i32>().ok()))
                                .unwrap_or(0)
                        })),
                    )
                };
                match r {
                    Ok(()) => pipe_send("OK"),
                    Err(e) => { let (c, m) = self.ox_err(e); send_err(c, &m); }
                }
            }
            "REG_COMMIT" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let cb_id: usize = p[2].parse().unwrap_or(0);
                if let Some(&db) = self.dbs.get(&id) {
                    if cb_id == 0 {
                        self.lib.sqlite3_commit_hook(db, None);
                    } else {
                        self.lib.sqlite3_commit_hook(
                            db,
                            Some(Box::new(move |_l| {
                                pipe_send(&format!("CB_INT {cb_id}"));
                                pipe_recv()
                                    .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<i32>().ok()))
                                    .unwrap_or(0)
                            })),
                        );
                    }
                }
                pipe_send("OK");
            }
            "REG_ROLLBACK" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let cb_id: usize = p[2].parse().unwrap_or(0);
                if let Some(&db) = self.dbs.get(&id) {
                    if cb_id == 0 {
                        self.lib.sqlite3_rollback_hook(db, None);
                    } else {
                        self.lib.sqlite3_rollback_hook(
                            db,
                            Some(Box::new(move |_l| {
                                pipe_send(&format!("CB_VOID {cb_id}"));
                                let _ = pipe_recv();
                            })),
                        );
                    }
                }
                pipe_send("OK");
            }
            "REG_UPDATE" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let cb_id: usize = p[2].parse().unwrap_or(0);
                if let Some(&db) = self.dbs.get(&id) {
                    if cb_id == 0 {
                        self.lib.sqlite3_update_hook(db, None);
                    } else {
                        self.lib.sqlite3_update_hook(
                            db,
                            Some(Box::new(move |_l, op, zdb, ztbl, rowid| {
                                pipe_send(&format!(
                                    "CB_UPD {cb_id} {op} {} {} {rowid}",
                                    hex_encode(zdb.map(|c| c.to_bytes()).unwrap_or(&[])),
                                    hex_encode(ztbl.map(|c| c.to_bytes()).unwrap_or(&[])),
                                ));
                                let _ = pipe_recv();
                            })),
                        );
                    }
                }
                pipe_send("OK");
            }
            "REG_WAL" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let cb_id: usize = p[2].parse().unwrap_or(0);
                if let Some(&db) = self.dbs.get(&id) {
                    if cb_id == 0 {
                        self.lib.sqlite3_wal_hook(db, None);
                    } else {
                        self.lib.sqlite3_wal_hook(
                            db,
                            Some(Box::new(move |_l, _d, zdb, pages| {
                                pipe_send(&format!(
                                    "CB_WAL {cb_id} {} {pages}",
                                    hex_encode(zdb.map(|c| c.to_bytes()).unwrap_or(&[])),
                                ));
                                pipe_recv()
                                    .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<i32>().ok()))
                                    .unwrap_or(0)
                            })),
                        );
                    }
                }
                pipe_send("OK");
            }
            "REG_PROGRESS" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let nops: i32 = p[2].parse().unwrap_or(0);
                let cb_id: usize = p[3].parse().unwrap_or(0);
                if let Some(&db) = self.dbs.get(&id) {
                    if cb_id == 0 || nops <= 0 {
                        self.lib.sqlite3_progress_handler(db, 0, None);
                    } else {
                        self.lib.sqlite3_progress_handler(
                            db,
                            nops,
                            Some(Box::new(move |_l| {
                                pipe_send(&format!("CB_INT {cb_id}"));
                                pipe_recv()
                                    .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<i32>().ok()))
                                    .unwrap_or(0)
                            })),
                        );
                    }
                }
                pipe_send("OK");
            }
            "BACKUP" => {
                let dst_id: u64 = p[1].parse().unwrap_or(0);
                let dst_name = String::from_utf8_lossy(&hex_decode(p[2])).into_owned();
                let src_id: u64 = p[3].parse().unwrap_or(0);
                let src_name = String::from_utf8_lossy(&hex_decode(p[4])).into_owned();
                let (Some(&dst), Some(&src)) = (self.dbs.get(&dst_id), self.dbs.get(&src_id)) else {
                    send_err(21, b"bad db handle");
                    return true;
                };
                match self.lib.sqlite3_backup_init(dst, dst_name.as_str(), src, src_name.as_str()) {
                    None => {
                        let rc = self.lib.sqlite3_errcode(dst).0;
                        let m = self.lib.sqlite3_errmsg(dst).map(|c| c.to_bytes().to_vec()).unwrap_or_default();
                        send_err(rc, &m);
                    }
                    Some(bk) => {
                        let _ = self.lib.sqlite3_backup_step(bk, -1);
                        let _ = BackupStep::Done;
                        match self.lib.sqlite3_backup_finish(bk) {
                            Ok(()) => pipe_send("OK"),
                            Err(e) => { let (c, m) = self.ox_err(e); send_err(c, &m); }
                        }
                    }
                }
            }
            "SERIALIZE" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let zdb = String::from_utf8_lossy(&hex_decode(p[2])).into_owned();
                let Some(&db) = self.dbs.get(&id) else { send_err(21, b"bad db handle"); return true; };
                let (h_opt, sz) = self.lib.sqlite3_serialize(db, Some(zdb.as_str()), SerializeFlags(0));
                match h_opt {
                    Some(h) if sz >= 0 => {
                        let bytes = self.lib.alloc_bytes(h, sz as usize).to_vec();
                        self.lib.sqlite3_free(h);
                        pipe_send(&format!("VAL {}", hex_encode(&bytes)));
                    }
                    _ => pipe_send("VAL H:"),
                }
            }
            "DESERIALIZE" => {
                let id: u64 = p[1].parse().unwrap_or(0);
                let zdb = String::from_utf8_lossy(&hex_decode(p[2])).into_owned();
                let mut data = hex_decode(p[3]);
                let flags: u32 = p[4].parse().unwrap_or(SQLITE_DESERIALIZE_FREEONCLOSE_C | SQLITE_DESERIALIZE_RESIZEABLE_C);
                let Some(&db) = self.dbs.get(&id) else { send_err(21, b"bad db handle"); return true; };
                let sz = data.len() as i64;
                match self.lib.sqlite3_deserialize(db, Some(zdb.as_str()), Some(&mut data), sz, DeserializeFlags(flags)) {
                    Ok(()) => pipe_send("OK"),
                    Err(e) => { let (c, m) = self.ox_err(e); send_err(c, &m); }
                }
            }
            other => {
                send_err(1, format!("unknown cmd {other}").as_bytes());
            }
        }
        true
    }

    fn do_eval(&mut self, db: Handle<sqlite3>, has_body: bool, sql: &[u8]) {
        let mut rest = sql;
        while !rest.is_empty() && !rest.iter().all(|b| b.is_ascii_whitespace()) {
            let (stmt_opt, tail) = match self.lib.sqlite3_prepare_v2(db, Some(rest)) {
                Ok(pair) => pair,
                Err(e) => {
                    let (c, m) = self.ox_err(e);
                    send_err(c, &m);
                    return;
                }
            };
            let tail_len = tail.len();
            if let Some(stmt) = stmt_opt {
                let nparams = self.lib.sqlite3_bind_parameter_count(stmt).max(0);
                if nparams > 0 {
                    let mut bmsg = format!("BIND {nparams}");
                    for i in 1..=nparams {
                        let nb = self
                            .lib
                            .sqlite3_bind_parameter_name(stmt, i)
                            .map(|c| c.to_bytes().to_vec())
                            .unwrap_or_default();
                        bmsg.push(' ');
                        bmsg.push_str(&hex_encode(&nb));
                    }
                    pipe_send(&bmsg);
                    let Some(resp) = pipe_recv() else {
                        let _ = self.lib.sqlite3_finalize(stmt);
                        return;
                    };
                    let parts: Vec<&str> = resp.split_whitespace().collect();
                    for i in 0..nparams as usize {
                        let idx = (i + 1) as i32;
                        let tag = parts.get(1 + i * 2).copied().unwrap_or("N");
                        let val = parts.get(2 + i * 2).map(|t| hex_decode(t)).unwrap_or_default();
                        let bres = match tag {
                            "I" => self.lib.sqlite3_bind_int64(stmt, idx, parse_i64_bytes(&val)),
                            "F" => self.lib.sqlite3_bind_double(stmt, idx, parse_f64_bytes(&val)),
                            "B" => self.lib.sqlite3_bind_blob(stmt, idx, Some(&val)),
                            "T" => self.lib.sqlite3_bind_text(stmt, idx, Some(&val)),
                            _ => self.lib.sqlite3_bind_null(stmt, idx),
                        };
                        if let Err(e) = bres {
                            let (c, m) = self.ox_err(e);
                            let _ = self.lib.sqlite3_finalize(stmt);
                            send_err(c, &m);
                            return;
                        }
                    }
                }
                let nc = self.lib.sqlite3_column_count(stmt).max(0) as usize;
                let mut col_names = Vec::with_capacity(nc);
                for c in 0..nc {
                    let nb = self
                        .lib
                        .sqlite3_column_name(stmt, c as i32)
                        .map(|cs| cs.to_bytes().to_vec())
                        .unwrap_or_default();
                    col_names.push(hex_encode(&nb));
                }
                let mut err: Option<(i32, Vec<u8>)> = None;
                let mut stop_eval = false;
                loop {
                    match self.lib.sqlite3_step(stmt) {
                        Ok(Step::Row) => {
                            let mut rmsg = format!("ROW {nc}");
                            for c in 0..nc {
                                rmsg.push(' ');
                                rmsg.push_str(&col_names[c]);
                                let dt = self.lib.sqlite3_column_type(stmt, c as i32);
                                if dt == Datatype::SQLITE_NULL {
                                    rmsg.push_str(" N H:");
                                } else if dt == Datatype::SQLITE_BLOB {
                                    let b = self.lib.sqlite3_column_blob(stmt, c as i32).unwrap_or(&[]);
                                    rmsg.push_str(&format!(" B {}", hex_encode(b)));
                                } else {
                                    let _ = self.lib.sqlite3_column_text(stmt, c as i32);
                                    let b = self.lib.sqlite3_column_blob(stmt, c as i32).unwrap_or(&[]);
                                    rmsg.push_str(&format!(" T {}", hex_encode(b)));
                                }
                            }
                            pipe_send(&rmsg);
                            if has_body {
                                loop {
                                    let Some(cmd) = pipe_recv() else {
                                        let _ = self.lib.sqlite3_finalize(stmt);
                                        return;
                                    };
                                    match cmd.as_str() {
                                        "NEXT" => break,
                                        "BREAK" | "STOP_ERR" => {
                                            stop_eval = true;
                                            break;
                                        }
                                        "QUIT" => {
                                            let _ = self.lib.sqlite3_finalize(stmt);
                                            self.dispatch_inner("QUIT");
                                            return;
                                        }
                                        _ => {
                                            let _ = self.dispatch_inner(&cmd);
                                        }
                                    }
                                }
                                if stop_eval {
                                    break;
                                }
                            }
                        }
                        Ok(Step::Done) => break,
                        Err(e) => {
                            err = Some(self.ox_err(e));
                            break;
                        }
                    }
                }
                let fin = self.lib.sqlite3_finalize(stmt);
                if stop_eval {
                    pipe_send("DONE");
                    return;
                }
                if let Some((code, m)) = err {
                    send_err(code, &m);
                    return;
                }
                if let Err(e) = fin {
                    let (code, m) = self.ox_err(e);
                    send_err(code, &m);
                    return;
                }
            }
            if tail_len >= rest.len() {
                break;
            }
            let consumed = rest.len() - tail_len;
            rest = &rest[consumed..];
        }
        pipe_send("DONE");
    }
}

fn main() {
    set_hook(Box::new(|_info| {
        // Keep panic output inside catch_unwind -> PANIC wire line.
    }));
    let args: Vec<String> = env::args().collect();
    let mut engine = String::new();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--engine" => {
                i += 1;
                engine = args.get(i).cloned().unwrap_or_default();
            }
            other => {
                eprintln!("unknown arg: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    if engine != "orig" && engine != "ox" {
        eprintln!("--engine must be orig or ox");
        std::process::exit(2);
    }
    pipe_init();

    let h = thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(move || {
            if engine == "orig" {
                let mut st = OrigState::new();
                while let Some(line) = pipe_recv() {
                    if !st.dispatch(&line) {
                        break;
                    }
                }
            } else {
                let mut st = OxState::new();
                while let Some(line) = pipe_recv() {
                    if !st.dispatch(&line) {
                        break;
                    }
                }
            }
        })
        .unwrap();
    let _ = h.join();
}
