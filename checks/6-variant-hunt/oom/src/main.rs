// Parameters that do not fit an instance's memory: C against ox-sqlite.
// usage: oom-diff <orig|ox> <case> <db path>
// One engine and one case per process, so both see the same ulimit and a
// panic or an abort stays in its case.
use std::ffi::{CStr, CString};
use std::io::Write;
use std::os::raw::{c_char, c_int, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;

/// Larger than the 64 MiB instance, well within the ulimit for C.
const BIG: usize = 100 << 20;
const BIGSQL: usize = 80 << 20;
/// Larger than any block of either engine (2^31 - 1).
const HUGE: usize = (1usize << 31) + 16;
const TRANSIENT: isize = -1;

/// A statement with a comment of `BIGSQL` bytes, in one allocation of its size:
/// `format!` doubles the string as it grows, and under the ulimit that aborted
/// the probe itself before the engine was called.
fn big_sql(head: &str) -> String {
    let mut s = String::with_capacity(BIGSQL + 64);
    s.push_str(head);
    s.push_str(" /* ");
    s.extend(std::iter::repeat('x').take(BIGSQL));
    s.push_str(" */");
    s
}

fn say(k: &str, v: impl std::fmt::Display) {
    println!("{k}={v}");
    let _ = std::io::stdout().flush();
}

// ---------------------------------------------------------------- C

type Xfunc = extern "C" fn(*mut c_void, c_int, *mut *mut c_void);

extern "C" {
    fn sqlite3_open(f: *const c_char, db: *mut *mut c_void) -> c_int;
    fn sqlite3_exec(db: *mut c_void, sql: *const c_char, cb: *const c_void, arg: *mut c_void, err: *mut *mut c_char) -> c_int;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const c_char, n: c_int, st: *mut *mut c_void, tail: *mut *const c_char) -> c_int;
    fn sqlite3_step(st: *mut c_void) -> c_int;
    fn sqlite3_finalize(st: *mut c_void) -> c_int;
    fn sqlite3_errcode(db: *mut c_void) -> c_int;
    fn sqlite3_errmsg(db: *mut c_void) -> *const c_char;
    fn sqlite3_column_int64(st: *mut c_void, i: c_int) -> i64;
    fn sqlite3_column_text(st: *mut c_void, i: c_int) -> *const c_char;
    fn sqlite3_bind_text(st: *mut c_void, i: c_int, p: *const c_char, n: c_int, d: isize) -> c_int;
    fn sqlite3_bind_blob(st: *mut c_void, i: c_int, p: *const c_void, n: c_int, d: isize) -> c_int;
    fn sqlite3_bind_blob64(st: *mut c_void, i: c_int, p: *const c_void, n: u64, d: isize) -> c_int;
    fn sqlite3_bind_text64(st: *mut c_void, i: c_int, p: *const c_char, n: u64, d: isize, enc: u8) -> c_int;
    fn sqlite3_blob_open(db: *mut c_void, zdb: *const c_char, t: *const c_char, c: *const c_char, row: i64, wr: c_int, out: *mut *mut c_void) -> c_int;
    fn sqlite3_blob_read(b: *mut c_void, z: *mut c_void, n: c_int, off: c_int) -> c_int;
    fn sqlite3_blob_write(b: *mut c_void, z: *const c_void, n: c_int, off: c_int) -> c_int;
    fn sqlite3_create_function_v2(db: *mut c_void, name: *const c_char, n: c_int, enc: c_int, app: *mut c_void, f: Option<Xfunc>, s: *const c_void, fin: *const c_void, d: *const c_void) -> c_int;
    fn sqlite3_result_text(ctx: *mut c_void, p: *const c_char, n: c_int, d: isize);
    fn sqlite3_result_blob(ctx: *mut c_void, p: *const c_void, n: c_int, d: isize);
    fn sqlite3_result_blob64(ctx: *mut c_void, p: *const c_void, n: u64, d: isize);
    fn sqlite3_result_text64(ctx: *mut c_void, p: *const c_char, n: u64, d: isize, enc: u8);
    fn sqlite3_malloc64(n: u64) -> *mut c_void;
    fn sqlite3_deserialize(db: *mut c_void, s: *const c_char, p: *mut u8, n: i64, cap: i64, f: u32) -> c_int;
    fn sqlite3_snprintf(n: c_int, z: *mut c_char, f: *const c_char, ...) -> *mut c_char;
    fn sqlite3_stricmp(a: *const c_char, b: *const c_char) -> c_int;
}

extern "C" fn f_text(ctx: *mut c_void, _: c_int, _: *mut *mut c_void) {
    let v = vec![b'a'; BIG];
    unsafe { sqlite3_result_text(ctx, v.as_ptr().cast(), BIG as c_int, TRANSIENT) }
}
extern "C" fn f_blob(ctx: *mut c_void, _: c_int, _: *mut *mut c_void) {
    let v = vec![b'a'; BIG];
    unsafe { sqlite3_result_blob(ctx, v.as_ptr().cast(), BIG as c_int, TRANSIENT) }
}
extern "C" fn f_blob64(ctx: *mut c_void, _: c_int, _: *mut *mut c_void) {
    let v = vec![0u8; HUGE];
    unsafe { sqlite3_result_blob64(ctx, v.as_ptr().cast(), HUGE as u64, TRANSIENT) }
}
extern "C" fn f_text64(ctx: *mut c_void, _: c_int, _: *mut *mut c_void) {
    let v = vec![0u8; HUGE];
    unsafe { sqlite3_result_text64(ctx, v.as_ptr().cast(), HUGE as u64, TRANSIENT, 1) }
}

unsafe fn cstr(p: *const c_char) -> String {
    if p.is_null() { "NULL".into() } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
}
unsafe fn c_err(db: *mut c_void) {
    say("errcode", sqlite3_errcode(db));
    say("errmsg", cstr(sqlite3_errmsg(db)));
}
unsafe fn c_open(path: &str) -> *mut c_void {
    let p = CString::new(path).unwrap();
    let mut db = ptr::null_mut();
    assert_eq!(sqlite3_open(p.as_ptr(), &mut db), 0);
    db
}
unsafe fn c_prep(db: *mut c_void, sql: &str) -> *mut c_void {
    let mut st = ptr::null_mut();
    let rc = sqlite3_prepare_v2(db, sql.as_ptr().cast(), sql.len() as c_int, &mut st, ptr::null_mut());
    assert_eq!(rc, 0, "prepare {sql}");
    st
}
unsafe fn c_exec(db: *mut c_void, sql: &str) -> c_int {
    let s = CString::new(sql).unwrap();
    sqlite3_exec(db, s.as_ptr(), ptr::null(), ptr::null_mut(), ptr::null_mut())
}
unsafe fn c_after_bind(db: *mut c_void, st: *mut c_void, rc: c_int) {
    say("bind_rc", rc);
    c_err(db);
    say("step", sqlite3_step(st));
    say("typeof", cstr(sqlite3_column_text(st, 0)));
    say("length", sqlite3_column_int64(st, 1));
}

unsafe fn orig(case: &str, path: &str) {
    match case {
        "setup" => {
            let db = c_open(path);
            assert_eq!(c_exec(db, &format!("CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB); INSERT INTO t VALUES(1, zeroblob({BIG}));")), 0);
            say("setup", "ok");
        }
        "bind_text" | "bind_blob" => {
            let db = c_open(":memory:");
            let st = c_prep(db, "SELECT typeof(?1), length(?1)");
            assert_eq!(sqlite3_bind_text(st, 1, "old".as_ptr().cast(), 3, TRANSIENT), 0);
            let v = vec![b'a'; BIG];
            let rc = if case == "bind_text" {
                sqlite3_bind_text(st, 1, v.as_ptr().cast(), BIG as c_int, TRANSIENT)
            } else {
                sqlite3_bind_blob(st, 1, v.as_ptr().cast(), BIG as c_int, TRANSIENT)
            };
            c_after_bind(db, st, rc);
        }
        "huge_bind_blob64" | "huge_bind_text64" => {
            let db = c_open(":memory:");
            let st = c_prep(db, "SELECT typeof(?1), length(?1)");
            assert_eq!(sqlite3_bind_text(st, 1, "old".as_ptr().cast(), 3, TRANSIENT), 0);
            let v = vec![0u8; HUGE];
            let rc = if case == "huge_bind_blob64" {
                sqlite3_bind_blob64(st, 1, v.as_ptr().cast(), HUGE as u64, TRANSIENT)
            } else {
                sqlite3_bind_text64(st, 1, v.as_ptr().cast(), HUGE as u64, TRANSIENT, 1)
            };
            c_after_bind(db, st, rc);
        }
        "huge_bind_range" | "huge_bind_busy" => {
            let db = c_open(":memory:");
            let st = c_prep(db, "SELECT ?1");
            if case == "huge_bind_busy" {
                say("first_step", sqlite3_step(st));
            }
            let v = vec![0u8; HUGE];
            let idx = if case == "huge_bind_range" { 5 } else { 1 };
            say("bind_rc", sqlite3_bind_blob64(st, idx, v.as_ptr().cast(), HUGE as u64, TRANSIENT));
            c_err(db);
        }
        "udf_text" | "udf_blob" | "huge_udf_blob64" | "huge_udf_text64" => {
            let db = c_open(":memory:");
            let f: Xfunc = match case {
                "udf_text" => f_text,
                "udf_blob" => f_blob,
                "huge_udf_blob64" => f_blob64,
                _ => f_text64,
            };
            let n = CString::new("big").unwrap();
            assert_eq!(sqlite3_create_function_v2(db, n.as_ptr(), 0, 1, ptr::null_mut(), Some(f), ptr::null(), ptr::null(), ptr::null()), 0);
            let st = c_prep(db, "SELECT length(big())");
            let rc = sqlite3_step(st);
            say("step", rc);
            if rc == 100 {
                say("length", sqlite3_column_int64(st, 0));
            }
            c_err(db);
            sqlite3_finalize(st);
            say("after", c_exec(db, "SELECT 1"));
        }
        "blob_read" | "blob_write" => {
            let db = c_open(path);
            let (m, t, c) = (CString::new("main").unwrap(), CString::new("t").unwrap(), CString::new("b").unwrap());
            let mut b = ptr::null_mut();
            assert_eq!(sqlite3_blob_open(db, m.as_ptr(), t.as_ptr(), c.as_ptr(), 1, 1, &mut b), 0);
            let mut v = vec![b'A'; BIG];
            if case == "blob_read" {
                say("rc", sqlite3_blob_read(b, v.as_mut_ptr().cast(), BIG as c_int, 0));
                say("first_byte", v[0]);
            } else {
                say("rc", sqlite3_blob_write(b, v.as_ptr().cast(), BIG as c_int, 0));
                c_err(db);
                let mut small = [9u8; 4];
                say("reread_rc", sqlite3_blob_read(b, small.as_mut_ptr().cast(), 4, 0));
                say("reread", format!("{small:?}"));
            }
        }
        "deserialize" => {
            let data = std::fs::read(path).unwrap();
            let db = c_open(":memory:");
            let p = sqlite3_malloc64(data.len() as u64);
            assert!(!p.is_null(), "sqlite3_malloc64");
            ptr::copy_nonoverlapping(data.as_ptr(), p.cast::<u8>(), data.len());
            let m = CString::new("main").unwrap();
            say("rc", sqlite3_deserialize(db, m.as_ptr(), p.cast(), data.len() as i64, data.len() as i64, 1));
            c_err(db);
            say("query", c_exec(db, "SELECT count(*) FROM t"));
        }
        "prepare" => {
            let db = c_open(":memory:");
            let sql = big_sql("SELECT 1");
            let mut st = ptr::null_mut();
            say("prepare_rc", sqlite3_prepare_v2(db, sql.as_ptr().cast(), sql.len() as c_int, &mut st, ptr::null_mut()));
            c_err(db);
        }
        "exec" => {
            let db = c_open(":memory:");
            let sql = big_sql("CREATE TABLE z(a)");
            say("exec_rc", c_exec(db, &sql));
            c_err(db);
        }
        "snprintf" => {
            let mut v = vec![b'z'; BIG];
            let f = CString::new("hi").unwrap();
            sqlite3_snprintf(BIG as c_int, v.as_mut_ptr().cast(), f.as_ptr());
            say("buf", format!("{:?}", &v[..4]));
        }
        "stricmp" => {
            let a = CString::new(vec![b'a'; BIGSQL]).unwrap();
            let b = CString::new("b").unwrap();
            say("sign", sqlite3_stricmp(a.as_ptr(), b.as_ptr()).signum());
        }
        "many" => {
            let mut all = Vec::new();
            for i in 1..=40 {
                let db = c_open(":memory:");
                assert_eq!(c_exec(db, "SELECT 1"), 0);
                all.push(db);
                say("opened", i);
            }
        }
        _ => panic!("unknown case {case}"),
    }
}

// ---------------------------------------------------------------- ox

use ox_sqlite::{sqlite3, sqlite3_context, sqlite3_stmt, sqlite3_value, DeserializeFlags, FunctionFlags, Handle, Library, Step, TextEncoding};

type Udf = Box<dyn Fn(&mut Library, Option<Handle<sqlite3_context>>, &[Handle<sqlite3_value>]) + Send + Sync>;

fn rc<T>(r: Result<T, ox_sqlite::Error>) -> i32 {
    match r { Ok(_) => 0, Err(e) => e.code }
}
fn step(l: &mut Library, st: Handle<sqlite3_stmt>) -> i32 {
    match l.sqlite3_step(st) { Ok(Step::Row) => 100, Ok(Step::Done) => 101, Err(e) => e.code }
}
fn x_err(l: &mut Library, db: Handle<sqlite3>) {
    let c = l.sqlite3_errcode(db).0;
    say("errcode", c);
    let m = l.sqlite3_errmsg(db).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "NULL".into());
    say("errmsg", m);
}
fn prep(l: &mut Library, db: Handle<sqlite3>, sql: &str) -> Handle<sqlite3_stmt> {
    l.sqlite3_prepare_v2(db, Some(sql.as_bytes())).expect("prepare").0.expect("stmt")
}
fn x_exec(l: &mut Library, db: Handle<sqlite3>, sql: &str) -> i32 {
    rc(l.sqlite3_exec(db, sql, None))
}
fn x_after_bind(l: &mut Library, db: Handle<sqlite3>, st: Handle<sqlite3_stmt>, r: i32) {
    say("bind_rc", r);
    x_err(l, db);
    let s = step(l, st);
    say("step", s);
    let t = l.sqlite3_column_text(st, 0).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "NULL".into());
    say("typeof", t);
    let n = l.sqlite3_column_int64(st, 1);
    say("length", n);
}

fn ox(case: &str, path: &str) {
    if case == "many" {
        let mut all = Vec::new();
        for i in 1..=40 {
            let mut l = Library::new();
            let db = l.sqlite3_open(":memory:").expect("open");
            assert_eq!(x_exec(&mut l, db, "SELECT 1"), 0);
            all.push((l, db));
            say("opened", i);
        }
        return;
    }
    let mut lib = Library::new();
    let l = &mut lib;
    match case {
        "bind_text" | "bind_blob" => {
            let db = l.sqlite3_open(":memory:").expect("open");
            let st = prep(l, db, "SELECT typeof(?1), length(?1)");
            l.sqlite3_bind_text(st, 1, Some(b"old")).expect("bind old");
            let v = vec![b'a'; BIG];
            let r = if case == "bind_text" { rc(l.sqlite3_bind_text(st, 1, Some(&v))) } else { rc(l.sqlite3_bind_blob(st, 1, Some(&v))) };
            x_after_bind(l, db, st, r);
        }
        "huge_bind_blob64" | "huge_bind_text64" => {
            let db = l.sqlite3_open(":memory:").expect("open");
            let st = prep(l, db, "SELECT typeof(?1), length(?1)");
            l.sqlite3_bind_text(st, 1, Some(b"old")).expect("bind old");
            let v = vec![0u8; HUGE];
            let r = if case == "huge_bind_blob64" {
                rc(l.sqlite3_bind_blob64(st, 1, Some(&v)))
            } else {
                rc(l.sqlite3_bind_text64(st, 1, Some(&v), TextEncoding::SQLITE_UTF8))
            };
            x_after_bind(l, db, st, r);
        }
        "huge_bind_range" | "huge_bind_busy" => {
            let db = l.sqlite3_open(":memory:").expect("open");
            let st = prep(l, db, "SELECT ?1");
            if case == "huge_bind_busy" {
                let s = step(l, st);
                say("first_step", s);
            }
            let v = vec![0u8; HUGE];
            let idx = if case == "huge_bind_range" { 5 } else { 1 };
            let r = rc(l.sqlite3_bind_blob64(st, idx, Some(&v)));
            say("bind_rc", r);
            x_err(l, db);
        }
        "udf_text" | "udf_blob" | "huge_udf_blob64" | "huge_udf_text64" => {
            let db = l.sqlite3_open(":memory:").expect("open");
            let kind = case.to_string();
            let f: Udf = Box::new(move |lib, ctx, _args| {
                let ctx = ctx.expect("ctx");
                match kind.as_str() {
                    "udf_text" => lib.sqlite3_result_text(ctx, Some(&vec![b'a'; BIG])),
                    "udf_blob" => lib.sqlite3_result_blob(ctx, Some(&vec![b'a'; BIG])),
                    "huge_udf_blob64" => lib.sqlite3_result_blob64(ctx, Some(&vec![0u8; HUGE])),
                    _ => lib.sqlite3_result_text64(ctx, Some(&vec![0u8; HUGE]), TextEncoding::SQLITE_UTF8),
                }
            });
            l.sqlite3_create_function_v2(db, "big", 0, FunctionFlags::SQLITE_UTF8, Some(f), None, None).expect("create function");
            let st = prep(l, db, "SELECT length(big())");
            let r = catch_unwind(AssertUnwindSafe(|| step(l, st)));
            match r {
                Ok(s) => {
                    say("step", s);
                    if s == 100 {
                        let n = l.sqlite3_column_int64(st, 0);
                        say("length", n);
                    }
                    x_err(l, db);
                    let _ = l.sqlite3_finalize(st);
                    let a = x_exec(l, db, "SELECT 1");
                    say("after", a);
                }
                Err(e) => {
                    say("PANIC", text(e.as_ref()));
                    // is the connection usable after the panic?
                    let a = catch_unwind(AssertUnwindSafe(|| {
                        let f = rc(l.sqlite3_finalize(st));
                        (f, x_exec(l, db, "SELECT 1"))
                    }));
                    match a {
                        Ok((f, a)) => say("after_panic", format!("finalize {f} exec {a}")),
                        Err(e) => say("after_panic", format!("PANIC {}", text(e.as_ref()))),
                    }
                }
            }
        }
        "blob_read" | "blob_write" => {
            let db = l.sqlite3_open(path).expect("open");
            let b = l.sqlite3_blob_open(db, "main", "t", "b", 1, 1).expect("blob_open");
            let mut v = vec![b'A'; BIG];
            if case == "blob_read" {
                let r = rc(l.sqlite3_blob_read(b, &mut v, 0));
                say("rc", r);
                say("first_byte", v[0]);
            } else {
                let r = rc(l.sqlite3_blob_write(b, &v, 0));
                say("rc", r);
                x_err(l, db);
                let mut small = [9u8; 4];
                let r = rc(l.sqlite3_blob_read(b, &mut small, 0));
                say("reread_rc", r);
                say("reread", format!("{small:?}"));
            }
        }
        "deserialize" => {
            let mut data = std::fs::read(path).unwrap();
            let n = data.len() as i64;
            let db = l.sqlite3_open(":memory:").expect("open");
            let r = rc(l.sqlite3_deserialize(db, Some("main"), Some(&mut data[..]), n, DeserializeFlags::SQLITE_DESERIALIZE_FREEONCLOSE));
            say("rc", r);
            x_err(l, db);
            let q = x_exec(l, db, "SELECT count(*) FROM t");
            say("query", q);
        }
        "prepare" => {
            let db = l.sqlite3_open(":memory:").expect("open");
            let sql = big_sql("SELECT 1");
            let r = rc(l.sqlite3_prepare_v2(db, Some(sql.as_bytes())));
            say("prepare_rc", r);
            x_err(l, db);
        }
        "exec" => {
            let db = l.sqlite3_open(":memory:").expect("open");
            let sql = big_sql("CREATE TABLE z(a)");
            let r = x_exec(l, db, &sql);
            say("exec_rc", r);
            x_err(l, db);
        }
        "snprintf" => {
            let mut v = vec![b'z'; BIG];
            l.sqlite3_snprintf(Some(&mut v[..]), "hi", &mut []);
            say("buf", format!("{:?}", &v[..4]));
        }
        "stricmp" => {
            let a = "a".repeat(BIGSQL);
            let s = l.sqlite3_stricmp(a.as_str(), "b");
            say("sign", s.signum());
        }
        _ => panic!("unknown case {case}"),
    }
}

fn text(e: &(dyn std::any::Any + Send)) -> String {
    let s = e.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| e.downcast_ref::<String>().cloned()).unwrap_or_default();
    s.replace(['\n', '\t'], " ").chars().take(220).collect()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (engine, case, path) = (a[1].as_str(), a[2].as_str(), a[3].as_str());
    if engine == "orig" {
        unsafe { orig(case, path) }
    } else if let Err(e) = catch_unwind(|| ox(case, path)) {
        say("PANIC", text(e.as_ref()));
    }
}
