// The original, through its C API.
use crate::{
    big_sql, big_sql16, big_text, live, log, say, take_log, Tok, BIG, BIG_TEXT, COUNT, HUGE,
};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::ptr;
use std::sync::atomic::Ordering;

type P = *mut c_void;
type S = *const c_char;
type Xfunc = extern "C" fn(P, c_int, *mut P);
type Xfinal = extern "C" fn(P);
type Destroy = extern "C" fn(P);
type Coll = extern "C" fn(P, c_int, *const c_void, c_int, *const c_void) -> c_int;
type Entry = extern "C" fn(P, *mut *mut c_char, *const c_void) -> c_int;
const TRANSIENT: isize = -1;

extern "C" {
    fn sqlite3_open(f: S, db: *mut P) -> c_int;
    fn sqlite3_close(db: P) -> c_int;
    fn sqlite3_close_v2(db: P) -> c_int;
    fn sqlite3_exec(db: P, sql: S, cb: *const c_void, arg: P, err: *mut *mut c_char) -> c_int;
    fn sqlite3_get_table(
        db: P,
        sql: S,
        out: *mut *mut *mut c_char,
        r: *mut c_int,
        c: *mut c_int,
        err: *mut *mut c_char,
    ) -> c_int;
    fn sqlite3_prepare_v2(db: P, sql: S, n: c_int, st: *mut P, tail: *mut S) -> c_int;
    fn sqlite3_prepare16_v2(
        db: P,
        sql: *const c_void,
        n: c_int,
        st: *mut P,
        tail: *mut *const c_void,
    ) -> c_int;
    fn sqlite3_step(st: P) -> c_int;
    fn sqlite3_reset(st: P) -> c_int;
    fn sqlite3_finalize(st: P) -> c_int;
    fn sqlite3_errcode(db: P) -> c_int;
    fn sqlite3_errmsg(db: P) -> S;
    fn sqlite3_column_count(st: P) -> c_int;
    fn sqlite3_column_text(st: P, i: c_int) -> S;
    fn sqlite3_column_blob(st: P, i: c_int) -> *const c_void;
    fn sqlite3_column_bytes(st: P, i: c_int) -> c_int;
    fn sqlite3_bind_text(st: P, i: c_int, p: S, n: c_int, d: isize) -> c_int;
    fn sqlite3_bind_pointer(st: P, i: c_int, p: P, t: S, d: Option<Destroy>) -> c_int;
    fn sqlite3_limit(db: P, id: c_int, v: c_int) -> c_int;
    fn sqlite3_hard_heap_limit64(n: i64) -> i64;
    fn sqlite3_memory_used() -> i64;
    fn sqlite3_interrupt(db: P);
    fn sqlite3_is_interrupted(db: P) -> c_int;
    fn sqlite3_complete(s: S) -> c_int;
    fn sqlite3_strglob(a: S, b: S) -> c_int;
    fn sqlite3_snprintf(n: c_int, z: *mut c_char, f: S, ...) -> *mut c_char;
    fn sqlite3_mprintf(f: S, ...) -> *mut c_char;
    fn sqlite3_malloc64(n: u64) -> P;
    fn sqlite3_free(p: P);
    fn sqlite3_auto_extension(f: Option<Entry>) -> c_int;
    fn sqlite3_reset_auto_extension();
    fn sqlite3_create_module_v2(
        db: P,
        name: S,
        m: *const c_void,
        app: P,
        d: Option<Destroy>,
    ) -> c_int;
    fn sqlite3_create_function(
        db: P,
        name: S,
        n: c_int,
        enc: c_int,
        app: P,
        f: Option<Xfunc>,
        s: Option<Xfunc>,
        e: Option<Xfinal>,
    ) -> c_int;
    fn sqlite3_create_function_v2(
        db: P,
        name: S,
        n: c_int,
        enc: c_int,
        app: P,
        f: Option<Xfunc>,
        s: Option<Xfunc>,
        e: Option<Xfinal>,
        d: Option<Destroy>,
    ) -> c_int;
    fn sqlite3_create_window_function(
        db: P,
        name: S,
        n: c_int,
        enc: c_int,
        app: P,
        s: Option<Xfunc>,
        e: Option<Xfinal>,
        v: Option<Xfinal>,
        i: Option<Xfunc>,
        d: Option<Destroy>,
    ) -> c_int;
    fn sqlite3_create_collation(db: P, name: S, enc: c_int, app: P, f: Option<Coll>) -> c_int;
    fn sqlite3_create_collation_v2(
        db: P,
        name: S,
        enc: c_int,
        app: P,
        f: Option<Coll>,
        d: Option<Destroy>,
    ) -> c_int;
    fn sqlite3_result_int(c: P, v: c_int);
    fn sqlite3_result_text(c: P, p: S, n: c_int, d: isize);
    fn sqlite3_result_error(c: P, p: S, n: c_int);
    fn sqlite3_result_blob64(c: P, p: *const c_void, n: u64, d: isize);
    fn sqlite3_user_data(c: P) -> P;
    fn sqlite3_commit_hook(db: P, f: Option<extern "C" fn(P) -> c_int>, a: P) -> P;
    fn sqlite3_rollback_hook(db: P, f: Option<extern "C" fn(P)>, a: P) -> P;
    fn sqlite3_update_hook(db: P, f: Option<extern "C" fn(P, c_int, S, S, i64)>, a: P) -> P;
    fn sqlite3_preupdate_hook(
        db: P,
        f: Option<extern "C" fn(P, P, c_int, S, S, i64, i64)>,
        a: P,
    ) -> P;
    fn sqlite3_progress_handler(db: P, n: c_int, f: Option<extern "C" fn(P) -> c_int>, a: P);
    fn sqlite3_busy_handler(db: P, f: Option<extern "C" fn(P, c_int) -> c_int>, a: P) -> c_int;
    fn sqlite3_set_authorizer(
        db: P,
        f: Option<extern "C" fn(P, c_int, S, S, S, S) -> c_int>,
        a: P,
    ) -> c_int;
    fn sqlite3_trace_v2(
        db: P,
        mask: u32,
        f: Option<extern "C" fn(u32, P, P, P) -> c_int>,
        a: P,
    ) -> c_int;
    fn sqlite3_blob_open(db: P, zdb: S, t: S, c: S, row: i64, wr: c_int, out: *mut P) -> c_int;
    fn sqlite3_blob_read(b: P, z: P, n: c_int, off: c_int) -> c_int;
    fn sqlite3_blob_write(b: P, z: *const c_void, n: c_int, off: c_int) -> c_int;
    fn sqlite3_blob_reopen(b: P, row: i64) -> c_int;
    fn sqlite3_blob_bytes(b: P) -> c_int;
    fn sqlite3_blob_close(b: P) -> c_int;
    fn sqlite3_backup_init(d: P, dn: S, s: P, sn: S) -> P;
    fn sqlite3_backup_step(b: P, n: c_int) -> c_int;
    fn sqlite3_backup_finish(b: P) -> c_int;
    fn sqlite3_deserialize(db: P, s: S, p: *mut u8, n: i64, cap: i64, f: u32) -> c_int;
    fn sqlite3session_create(db: P, zdb: S, out: *mut P) -> c_int;
    fn sqlite3session_attach(s: P, t: S) -> c_int;
    fn sqlite3session_changeset(s: P, n: *mut c_int, out: *mut P) -> c_int;
    fn sqlite3session_delete(s: P);
    fn sqlite3changeset_start(it: *mut P, n: c_int, p: P) -> c_int;
    fn sqlite3changeset_next(it: P) -> c_int;
    fn sqlite3changeset_finalize(it: P) -> c_int;
    fn sqlite3changeset_conflict(it: P, i: c_int, v: *mut P) -> c_int;
    fn sqlite3changeset_invert(n: c_int, p: *const c_void, no: *mut c_int, o: *mut P) -> c_int;
    fn sqlite3changeset_concat(
        na: c_int,
        a: P,
        nb: c_int,
        b: P,
        no: *mut c_int,
        o: *mut P,
    ) -> c_int;
    fn sqlite3changeset_apply(
        db: P,
        n: c_int,
        p: P,
        f: Option<extern "C" fn(P, S) -> c_int>,
        c: Option<extern "C" fn(P, c_int, P) -> c_int>,
        a: P,
    ) -> c_int;
    fn sqlite3_value_text(v: P) -> S;
}

// ---- helpers

unsafe fn text(p: S) -> String {
    if p.is_null() {
        "NULL".into()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}
fn cs(s: &str) -> CString {
    CString::new(s).unwrap()
}
unsafe fn open(path: &str) -> P {
    let p = cs(path);
    let mut db: P = ptr::null_mut();
    assert_eq!(sqlite3_open(p.as_ptr(), &mut db), 0);
    db
}
unsafe fn prep(db: P, sql: &str) -> P {
    let s = cs(sql);
    let mut st: P = ptr::null_mut();
    let rc = sqlite3_prepare_v2(db, s.as_ptr(), -1, &mut st, ptr::null_mut());
    assert_eq!(rc, 0, "prepare {sql}: {}", text(sqlite3_errmsg(db)));
    st
}
unsafe fn exec(db: P, sql: &str) -> c_int {
    let s = cs(sql);
    sqlite3_exec(
        db,
        s.as_ptr(),
        ptr::null(),
        ptr::null_mut(),
        ptr::null_mut(),
    )
}
/// The rows of one statement, and the error if there is one.
unsafe fn q(db: P, sql: &str) -> String {
    let s = cs(sql);
    let mut st: P = ptr::null_mut();
    let rc = sqlite3_prepare_v2(db, s.as_ptr(), -1, &mut st, ptr::null_mut());
    if rc != 0 {
        return format!("err {rc} {}", text(sqlite3_errmsg(db)));
    }
    let mut out = String::new();
    loop {
        let rc = sqlite3_step(st);
        if rc == 101 {
            break;
        }
        if rc != 100 {
            out.push_str(&format!("err {rc} {}", text(sqlite3_errmsg(db))));
            break;
        }
        let mut cols: Vec<String> = Vec::new();
        for i in 0..sqlite3_column_count(st) {
            cols.push(text(sqlite3_column_text(st, i)));
        }
        out.push_str(&format!("[{}]", cols.join("|")));
    }
    sqlite3_finalize(st);
    out
}
unsafe fn err(db: P) {
    say("errcode", sqlite3_errcode(db));
    say("errmsg", text(sqlite3_errmsg(db)));
}
/// The bytes of a database file made for the case.
unsafe fn image(dir: &str) -> Vec<u8> {
    let path = format!("{dir}/image.db");
    let db = open(&path);
    assert_eq!(
        exec(
            db,
            "CREATE TABLE t(a,b); INSERT INTO t VALUES(1,'x'),(2,'y');"
        ),
        0
    );
    sqlite3_close(db);
    std::fs::read(&path).unwrap()
}

fn tok() -> P {
    Box::into_raw(Box::new(Tok::new())).cast()
}
extern "C" fn drop_tok(p: P) {
    drop(unsafe { Box::from_raw(p as *mut Tok) });
}

// ---- callbacks

extern "C" fn f_int(c: P, _: c_int, _: *mut P) {
    unsafe { sqlite3_result_int(c, 7) }
}
extern "C" fn f_final(_: P) {}
extern "C" fn coll(_: P, na: c_int, a: *const c_void, nb: c_int, b: *const c_void) -> c_int {
    let (a, b) = unsafe {
        (
            std::slice::from_raw_parts(a as *const u8, na as usize),
            std::slice::from_raw_parts(b as *const u8, nb as usize),
        )
    };
    b.cmp(a) as c_int
}
extern "C" fn h_int(_: P) -> c_int {
    0
}
extern "C" fn h_void(_: P) {}
extern "C" fn h_update(_: P, _: c_int, _: S, _: S, _: i64) {}
extern "C" fn h_busy(_: P, _: c_int) -> c_int {
    0
}
extern "C" fn h_auth(_: P, _: c_int, _: S, _: S, _: S, _: S) -> c_int {
    0
}
extern "C" fn h_trace(_: u32, _: P, _: P, _: P) -> c_int {
    0
}
extern "C" fn log_rollback(_: P) {
    log("rollback");
}
extern "C" fn log_trace(_: u32, _: P, _: P, _: P) -> c_int {
    log("trace_close");
    0
}
extern "C" fn count_preupdate(_: P, _: P, _: c_int, _: S, _: S, _: i64, _: i64) {
    COUNT.fetch_add(1, Ordering::SeqCst);
}
extern "C" fn entry_error(_: P, err: *mut *mut c_char, _: *const c_void) -> c_int {
    let t = cs(&big_text(BIG_TEXT));
    unsafe { *err = sqlite3_mprintf(c"%s".as_ptr(), t.as_ptr()) };
    1
}
extern "C" fn entry_small_error(_: P, err: *mut *mut c_char, _: *const c_void) -> c_int {
    unsafe { *err = sqlite3_mprintf(c"%s".as_ptr(), c"no".as_ptr()) };
    1
}
extern "C" fn x_create(
    _: P,
    _: P,
    _: c_int,
    _: *const S,
    _: *mut P,
    err: *mut *mut c_char,
) -> c_int {
    let t = cs(&big_text(BIG_TEXT));
    unsafe { *err = sqlite3_mprintf(c"%s".as_ptr(), t.as_ptr()) };
    1
}
extern "C" fn f_int_then_huge(c: P, _: c_int, _: *mut P) {
    let v = vec![0u8; HUGE];
    unsafe {
        sqlite3_result_int(c, 5);
        sqlite3_result_blob64(c, v.as_ptr().cast(), HUGE as u64, TRANSIENT);
    }
}
extern "C" fn f_huge_then_int(c: P, _: c_int, _: *mut P) {
    let v = vec![0u8; HUGE];
    unsafe {
        sqlite3_result_blob64(c, v.as_ptr().cast(), HUGE as u64, TRANSIENT);
        sqlite3_result_int(c, 5);
    }
}
extern "C" fn f_big_text(c: P, _: c_int, _: *mut P) {
    let v = vec![b'a'; BIG];
    unsafe { sqlite3_result_text(c, v.as_ptr().cast(), BIG as c_int, TRANSIENT) }
}
extern "C" fn f_big_error(c: P, _: c_int, _: *mut P) {
    let v = vec![b'a'; BIG];
    unsafe { sqlite3_result_error(c, v.as_ptr().cast(), BIG as c_int) }
}
extern "C" fn f_api(c: P, _: c_int, _: *mut P) {
    unsafe {
        let db = sqlite3_user_data(c);
        let rc = sqlite3_create_function_v2(
            db,
            c"f_api".as_ptr(),
            0,
            1,
            ptr::null_mut(),
            Some(f_int),
            None,
            None,
            None,
        );
        log(&format!("redefine {rc}"));
        log(&format!("close {}", sqlite3_close(db)));
        log(&format!("nested {}", q(db, "SELECT count(*) FROM t")));
        log(&format!("nested_error {}", q(db, "SELECT nope FROM t")));
        sqlite3_result_int(c, 1);
    }
}
extern "C" fn commit_second(_: P) -> c_int {
    log("second");
    0
}
extern "C" fn commit_first(db: P) -> c_int {
    log("first");
    unsafe { sqlite3_commit_hook(db, Some(commit_second), ptr::null_mut()) };
    0
}
extern "C" fn conflict(arg: P, kind: c_int, it: P) -> c_int {
    unsafe {
        let mut v: P = ptr::null_mut();
        let rc = sqlite3changeset_conflict(it, 1, &mut v);
        let t = if v.is_null() {
            "none".to_string()
        } else {
            text(sqlite3_value_text(v))
        };
        log(&format!("kind {kind} conflict {rc} {t}"));
    }
    arg as usize as c_int
}

// ---- cases

unsafe fn register_plain(db: P, all: &mut Vec<P>) {
    let t = tok();
    assert_eq!(
        sqlite3_create_function(db, c"f".as_ptr(), 0, 1, t, Some(f_int), None, None),
        0
    );
    all.push(t);
}
unsafe fn register_collation(db: P, all: &mut Vec<P>) {
    let t = tok();
    assert_eq!(
        sqlite3_create_collation(db, c"revc".as_ptr(), 1, t, Some(coll)),
        0
    );
    all.push(t);
}
unsafe fn register_hooks(db: P, all: &mut Vec<P>) {
    let t: Vec<P> = (0..7).map(|_| tok()).collect();
    sqlite3_commit_hook(db, Some(h_int), t[0]);
    sqlite3_rollback_hook(db, Some(h_void), t[1]);
    sqlite3_update_hook(db, Some(h_update), t[2]);
    sqlite3_progress_handler(db, 1000, Some(h_int), t[3]);
    assert_eq!(sqlite3_busy_handler(db, Some(h_busy), t[4]), 0);
    assert_eq!(sqlite3_set_authorizer(db, Some(h_auth), t[5]), 0);
    assert_eq!(sqlite3_trace_v2(db, 1, Some(h_trace), t[6]), 0);
    all.extend(t);
}

/// What these registrations point to is the program's in C: it frees it when
/// the connection is gone, after the last handle.
unsafe fn zombie(case: &str) {
    for _ in 0..3 {
        let mut all: Vec<P> = Vec::new();
        let db = open(":memory:");
        assert_eq!(
            exec(
                db,
                "CREATE TABLE t(a,b); INSERT INTO t VALUES(1,x'00112233');"
            ),
            0
        );
        match case {
            "zombie_collation" => register_collation(db, &mut all),
            "zombie_hooks" => register_hooks(db, &mut all),
            "control_zombie_v2" => {
                assert_eq!(
                    sqlite3_create_function_v2(
                        db,
                        c"f".as_ptr(),
                        0,
                        1,
                        tok(),
                        Some(f_int),
                        None,
                        None,
                        Some(drop_tok)
                    ),
                    0
                );
                assert_eq!(
                    sqlite3_create_collation_v2(
                        db,
                        c"revc".as_ptr(),
                        1,
                        tok(),
                        Some(coll),
                        Some(drop_tok)
                    ),
                    0
                );
            }
            _ => register_plain(db, &mut all),
        }
        match case {
            "zombie_by_blob_close" => {
                let mut b: P = ptr::null_mut();
                assert_eq!(
                    sqlite3_blob_open(
                        db,
                        c"main".as_ptr(),
                        c"t".as_ptr(),
                        c"b".as_ptr(),
                        1,
                        0,
                        &mut b
                    ),
                    0
                );
                say("close_v2", sqlite3_close_v2(db));
                say("live_zombie", live());
                say("last", sqlite3_blob_close(b));
            }
            "zombie_by_backup_finish" => {
                let dst = open(":memory:");
                let b = sqlite3_backup_init(dst, c"main".as_ptr(), db, c"main".as_ptr());
                assert!(!b.is_null());
                say("step", sqlite3_backup_step(b, 1));
                say("close_v2", sqlite3_close_v2(db));
                say("live_zombie", live());
                say("last", sqlite3_backup_finish(b));
                sqlite3_close(dst);
            }
            "control_finalize_then_close" => {
                let st = prep(db, "SELECT f() FROM t");
                say("step", sqlite3_step(st));
                say("live_open", live());
                say("last", sqlite3_finalize(st));
                say("close_v2", sqlite3_close_v2(db));
            }
            _ => {
                let st = prep(db, "SELECT a FROM t");
                say("step", sqlite3_step(st));
                say("close_v2", sqlite3_close_v2(db));
                say("live_zombie", live());
                say("last", sqlite3_finalize(st));
            }
        }
        for t in all {
            drop_tok(t);
        }
        say("live_after", live());
    }
}

unsafe fn text_error_over_limit(module: bool) {
    let keep = open(":memory:");
    assert_eq!(exec(keep, "CREATE TABLE t(a); INSERT INTO t VALUES(1);"), 0);
    if module {
        let mut m = [0usize; 40];
        m[1] = x_create as *const () as usize;
        m[2] = x_create as *const () as usize;
        assert_eq!(
            sqlite3_create_module_v2(
                keep,
                c"m".as_ptr(),
                m.as_ptr().cast(),
                ptr::null_mut(),
                None
            ),
            0
        );
        sqlite3_hard_heap_limit64(sqlite3_memory_used() + (1 << 20));
        say("create", q(keep, "CREATE VIRTUAL TABLE v USING m"));
        sqlite3_hard_heap_limit64(0);
        say("other", q(keep, "SELECT count(*) FROM t"));
        sqlite3_close(keep);
        return;
    }
    assert_eq!(sqlite3_auto_extension(Some(entry_error)), 0);
    sqlite3_hard_heap_limit64(sqlite3_memory_used() + (1 << 20));
    let mut db: P = ptr::null_mut();
    say("open", sqlite3_open(c":memory:".as_ptr(), &mut db));
    say("open_msg", text(sqlite3_errmsg(db)));
    sqlite3_close(db);
    sqlite3_hard_heap_limit64(0);
    sqlite3_reset_auto_extension();
    say("other", q(keep, "SELECT count(*) FROM t"));
    let again = open(":memory:");
    say("again", q(again, "SELECT 1"));
}

unsafe fn changeset(db: P, sql: &str) -> Vec<u8> {
    let mut s: P = ptr::null_mut();
    assert_eq!(sqlite3session_create(db, c"main".as_ptr(), &mut s), 0);
    assert_eq!(sqlite3session_attach(s, ptr::null()), 0);
    assert_eq!(exec(db, sql), 0);
    let mut n: c_int = 0;
    let mut p: P = ptr::null_mut();
    assert_eq!(sqlite3session_changeset(s, &mut n, &mut p), 0);
    let v = std::slice::from_raw_parts(p as *const u8, n as usize).to_vec();
    sqlite3_free(p);
    sqlite3session_delete(s);
    v
}

unsafe fn deser(db: P, schema: &str, img: &[u8], flags: u32) -> c_int {
    let p = sqlite3_malloc64(img.len() as u64) as *mut u8;
    assert!(!p.is_null());
    ptr::copy_nonoverlapping(img.as_ptr(), p, img.len());
    let s = cs(schema);
    // (FREEONCLOSE: C frees the buffer, also when it fails)
    sqlite3_deserialize(
        db,
        s.as_ptr(),
        p,
        img.len() as i64,
        img.len() as i64,
        flags | 1,
    )
}

pub unsafe fn run(case: &str, dir: &str) {
    match case {
        "zombie_function"
        | "zombie_collation"
        | "zombie_hooks"
        | "zombie_by_blob_close"
        | "zombie_by_backup_finish"
        | "control_zombie_v2"
        | "control_finalize_then_close" => zombie(case),

        "zombie_finalize_error" => {
            let db = open(":memory:");
            assert_eq!(
                exec(db, "CREATE TABLE t(a UNIQUE); INSERT INTO t VALUES(1);"),
                0
            );
            let st = prep(db, "INSERT INTO t VALUES(1)");
            say("step", sqlite3_step(st));
            say("close_v2", sqlite3_close_v2(db));
            say("finalize", sqlite3_finalize(st));
            let again = open(":memory:");
            say("again", q(again, "SELECT 1"));
        }
        "zombie_callbacks_at_the_end" => {
            let db = open(":memory:");
            sqlite3_rollback_hook(db, Some(log_rollback), ptr::null_mut());
            assert_eq!(sqlite3_trace_v2(db, 8, Some(log_trace), ptr::null_mut()), 0);
            assert_eq!(
                exec(db, "CREATE TABLE t(a); BEGIN; INSERT INTO t VALUES(1);"),
                0
            );
            let st = prep(db, "SELECT a FROM t");
            say("step", sqlite3_step(st));
            say("close_v2", sqlite3_close_v2(db));
            say("log_close", take_log());
            say("finalize", sqlite3_finalize(st));
            say("log_finalize", take_log());
        }

        "collation_v2_bad_encoding" => {
            let db = open(":memory:");
            let t = tok();
            let rc = sqlite3_create_collation_v2(
                db,
                c"revc".as_ptr(),
                99,
                t,
                Some(coll),
                Some(drop_tok),
            );
            say("rc", rc);
            // (documented: the destructor is not called on failure)
            if rc != 0 {
                drop_tok(t);
            }
            say("live", live());
            say("close", sqlite3_close(db));
            say("live_closed", live());
        }
        "collation_v2_busy" => {
            let db = open(":memory:");
            assert_eq!(
                exec(db, "CREATE TABLE t(a); INSERT INTO t VALUES('a'),('b');"),
                0
            );
            assert_eq!(
                sqlite3_create_collation_v2(
                    db,
                    c"revc".as_ptr(),
                    1,
                    tok(),
                    Some(coll),
                    Some(drop_tok)
                ),
                0
            );
            let st = prep(db, "SELECT a FROM t ORDER BY a COLLATE revc");
            say("step", sqlite3_step(st));
            let t = tok();
            let rc =
                sqlite3_create_collation_v2(db, c"revc".as_ptr(), 1, t, Some(coll), Some(drop_tok));
            say("rc", rc);
            if rc != 0 {
                drop_tok(t);
            }
            err(db);
            say("live", live());
            say("step", sqlite3_step(st));
            sqlite3_finalize(st);
            say("close", sqlite3_close(db));
            say("live_closed", live());
        }
        "function_v2_refused" => {
            let db = open(":memory:");
            let long = cs(&big_text(256));
            let f = c"f".as_ptr();
            say(
                "args",
                sqlite3_create_function_v2(
                    db,
                    f,
                    1001,
                    1,
                    tok(),
                    Some(f_int),
                    None,
                    None,
                    Some(drop_tok),
                ),
            );
            say("live", live());
            say(
                "name",
                sqlite3_create_function_v2(
                    db,
                    long.as_ptr(),
                    0,
                    1,
                    tok(),
                    Some(f_int),
                    None,
                    None,
                    Some(drop_tok),
                ),
            );
            say("live", live());
            say(
                "both",
                sqlite3_create_function_v2(
                    db,
                    f,
                    0,
                    1,
                    tok(),
                    Some(f_int),
                    Some(f_int),
                    None,
                    Some(drop_tok),
                ),
            );
            say("live", live());
            say(
                "good",
                sqlite3_create_function_v2(
                    db,
                    f,
                    0,
                    1,
                    tok(),
                    Some(f_int),
                    None,
                    None,
                    Some(drop_tok),
                ),
            );
            let st = prep(db, "SELECT f() UNION ALL SELECT f()");
            say("step", sqlite3_step(st));
            say(
                "busy",
                sqlite3_create_function_v2(
                    db,
                    f,
                    0,
                    1,
                    tok(),
                    Some(f_int),
                    None,
                    None,
                    Some(drop_tok),
                ),
            );
            say("live", live());
            sqlite3_finalize(st);
            say(
                "replace",
                sqlite3_create_function_v2(
                    db,
                    f,
                    0,
                    1,
                    tok(),
                    Some(f_int),
                    None,
                    None,
                    Some(drop_tok),
                ),
            );
            say("live", live());
            say("close", sqlite3_close(db));
            say("live_closed", live());
        }
        "bind_pointer_refused" => {
            let db = open(":memory:");
            let st = prep(db, "SELECT ?1 IS NULL");
            say(
                "range",
                sqlite3_bind_pointer(st, 2, tok(), c"t".as_ptr(), Some(drop_tok)),
            );
            say("live", live());
            say(
                "good",
                sqlite3_bind_pointer(st, 1, tok(), c"t".as_ptr(), Some(drop_tok)),
            );
            say("live", live());
            say("step", sqlite3_step(st));
            say(
                "active",
                sqlite3_bind_pointer(st, 1, tok(), c"t".as_ptr(), Some(drop_tok)),
            );
            say("live", live());
            sqlite3_finalize(st);
            say("live_end", live());
        }

        "autoext_error_text_over_heap_limit" => text_error_over_limit(false),
        "module_error_text_over_heap_limit" => text_error_over_limit(true),
        "control_autoext_error_text" => {
            assert_eq!(sqlite3_auto_extension(Some(entry_small_error)), 0);
            let mut db: P = ptr::null_mut();
            say("open", sqlite3_open(c":memory:".as_ptr(), &mut db));
            say("open_msg", text(sqlite3_errmsg(db)));
            sqlite3_close(db);
            sqlite3_reset_auto_extension();
            say("again", q(open(":memory:"), "SELECT 1"));
        }

        "complete_big" | "control_complete_big_no_limit" => {
            let db = open(":memory:");
            let t = CString::new(big_text(BIG)).unwrap();
            say("complete", sqlite3_complete(t.as_ptr()));
            say("other", q(db, "SELECT 1"));
        }
        "strglob_big" => {
            let db = open(":memory:");
            let t = CString::new(big_text(BIG)).unwrap();
            say("strglob", sqlite3_strglob(c"a*".as_ptr(), t.as_ptr()));
            say("other", q(db, "SELECT 1"));
        }

        "exec_big_sql_limit"
        | "get_table_big_sql_limit"
        | "prepare16_big_sql_limit"
        | "control_exec_big_sql_no_ulimit" => {
            let db = open(":memory:");
            sqlite3_limit(db, 1, 1_000_000);
            if case == "prepare16_big_sql_limit" {
                let v = big_sql16();
                let mut st: P = ptr::null_mut();
                say(
                    "rc",
                    sqlite3_prepare16_v2(
                        db,
                        v.as_ptr().cast(),
                        v.len() as c_int,
                        &mut st,
                        ptr::null_mut(),
                    ),
                );
            } else {
                // (from_vec would add the NUL in place: big_sql has the room)
                let s = CString::new(big_sql()).unwrap();
                if case == "get_table_big_sql_limit" {
                    let mut out: *mut *mut c_char = ptr::null_mut();
                    let (mut r, mut c) = (0, 0);
                    say(
                        "rc",
                        sqlite3_get_table(
                            db,
                            s.as_ptr(),
                            &mut out,
                            &mut r,
                            &mut c,
                            ptr::null_mut(),
                        ),
                    );
                } else {
                    say(
                        "rc",
                        sqlite3_exec(
                            db,
                            s.as_ptr(),
                            ptr::null(),
                            ptr::null_mut(),
                            ptr::null_mut(),
                        ),
                    );
                }
            }
            err(db);
            say("other", q(db, "SELECT 1"));
        }
        "bind_text_big_length_limit" => {
            let db = open(":memory:");
            sqlite3_limit(db, 0, 1_000_000);
            let st = prep(db, "SELECT typeof(?1)");
            let v = vec![b'a'; BIG];
            say(
                "rc",
                sqlite3_bind_text(st, 1, v.as_ptr().cast(), BIG as c_int, TRANSIENT),
            );
            err(db);
            say("step", sqlite3_step(st));
            say("typeof", text(sqlite3_column_text(st, 0)));
        }
        "result_big_length_limit" => {
            let db = open(":memory:");
            sqlite3_limit(db, 0, 1_000_000);
            assert_eq!(
                sqlite3_create_function_v2(
                    db,
                    c"t".as_ptr(),
                    0,
                    1,
                    ptr::null_mut(),
                    Some(f_big_text),
                    None,
                    None,
                    None
                ),
                0
            );
            assert_eq!(
                sqlite3_create_function_v2(
                    db,
                    c"e".as_ptr(),
                    0,
                    1,
                    ptr::null_mut(),
                    Some(f_big_error),
                    None,
                    None,
                    None
                ),
                0
            );
            say("text", q(db, "SELECT length(t())"));
            let r = q(db, "SELECT length(e())");
            say("error_len", r.len());
            say("error", r.chars().take(60).collect::<String>());
            say("other", q(db, "SELECT 1"));
        }
        "result_int_around_huge_blob" => {
            let db = open(":memory:");
            assert_eq!(
                sqlite3_create_function_v2(
                    db,
                    c"a".as_ptr(),
                    0,
                    1,
                    ptr::null_mut(),
                    Some(f_int_then_huge),
                    None,
                    None,
                    None
                ),
                0
            );
            assert_eq!(
                sqlite3_create_function_v2(
                    db,
                    c"b".as_ptr(),
                    0,
                    1,
                    ptr::null_mut(),
                    Some(f_huge_then_int),
                    None,
                    None,
                    None
                ),
                0
            );
            say("int_then_huge", q(db, "SELECT a()"));
            say("huge_then_int", q(db, "SELECT b()"));
        }

        "function_name_big" | "function_v2_name_big" | "window_name_big" => {
            let db = open(":memory:");
            let name = CString::new(big_text(BIG)).unwrap();
            let t = tok();
            let rc = match case {
                "function_v2_name_big" => sqlite3_create_function_v2(
                    db,
                    name.as_ptr(),
                    0,
                    1,
                    t,
                    Some(f_int),
                    None,
                    None,
                    Some(drop_tok),
                ),
                "window_name_big" => sqlite3_create_window_function(
                    db,
                    name.as_ptr(),
                    0,
                    1,
                    t,
                    Some(f_int),
                    Some(f_final),
                    Some(f_final),
                    Some(f_int),
                    Some(drop_tok),
                ),
                _ => {
                    let rc = sqlite3_create_function(
                        db,
                        name.as_ptr(),
                        0,
                        1,
                        t,
                        Some(f_int),
                        None,
                        None,
                    );
                    drop_tok(t);
                    rc
                }
            };
            say("rc", rc);
            say("live", live());
            say("other", q(db, "SELECT 1"));
        }

        "setup_blob" => {
            let db = open(&format!("{dir}/db"));
            assert_eq!(exec(db, &format!("CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB); INSERT INTO t VALUES(1, zeroblob({BIG}));")), 0);
            say("setup", "ok");
        }
        "blob_write_big_preupdate" => {
            let db = open(&format!("{dir}/db"));
            assert_eq!(exec(db, "BEGIN"), 0);
            sqlite3_preupdate_hook(db, Some(count_preupdate), ptr::null_mut());
            let mut b: P = ptr::null_mut();
            assert_eq!(
                sqlite3_blob_open(
                    db,
                    c"main".as_ptr(),
                    c"t".as_ptr(),
                    c"b".as_ptr(),
                    1,
                    1,
                    &mut b
                ),
                0
            );
            let v = vec![b'z'; BIG];
            say(
                "write",
                sqlite3_blob_write(b, v.as_ptr().cast(), BIG as c_int, 0),
            );
            say("preupdate_calls", COUNT.load(Ordering::SeqCst));
            say("close", sqlite3_blob_close(b));
            say("rollback", exec(db, "ROLLBACK"));
        }
        "blob_big_out_of_range" => {
            let db = open(&format!("{dir}/db"));
            let mut b: P = ptr::null_mut();
            assert_eq!(
                sqlite3_blob_open(
                    db,
                    c"main".as_ptr(),
                    c"t".as_ptr(),
                    c"b".as_ptr(),
                    1,
                    1,
                    &mut b
                ),
                0
            );
            let mut v = vec![b'z'; BIG];
            say(
                "read_negative",
                sqlite3_blob_read(b, v.as_mut_ptr().cast(), BIG as c_int, -1),
            );
            say(
                "read_past",
                sqlite3_blob_read(b, v.as_mut_ptr().cast(), BIG as c_int, 1),
            );
            say("untouched", v[0] == b'z' && v[BIG - 1] == b'z');
            say(
                "write_past",
                sqlite3_blob_write(b, v.as_ptr().cast(), BIG as c_int, 1),
            );
            err(db);
            say(
                "read_first",
                sqlite3_blob_read(b, v.as_mut_ptr().cast(), 4, 0),
            );
            say("first_bytes", format!("{:?}", &v[..4]));
            say("close", sqlite3_blob_close(b));
        }
        "blob_small_bounds" => {
            let db = open(":memory:");
            assert_eq!(exec(db, "CREATE TABLE t(id INTEGER PRIMARY KEY, b); INSERT INTO t VALUES(1,x'0011223344'),(2,x''),(3,5);"), 0);
            let mut b: P = ptr::null_mut();
            assert_eq!(
                sqlite3_blob_open(
                    db,
                    c"main".as_ptr(),
                    c"t".as_ptr(),
                    c"b".as_ptr(),
                    1,
                    1,
                    &mut b
                ),
                0
            );
            let mut v = [9u8; 4];
            for (n, off) in [
                (0, 0),
                (0, 5),
                (0, 6),
                (0, -1),
                (4, 1),
                (4, 2),
                (4, -1),
                (4, i32::MAX),
                (1, 5),
            ] {
                let r = sqlite3_blob_read(b, v.as_mut_ptr().cast(), n, off);
                let w = sqlite3_blob_write(b, v.as_ptr().cast(), n, off);
                say(
                    &format!("n{n}_off{off}"),
                    format!(
                        "{r} {w} {v:?} {} {}",
                        sqlite3_errcode(db),
                        text(sqlite3_errmsg(db))
                    ),
                );
            }
            for row in [2, 3, 1, 9] {
                let rc = sqlite3_blob_reopen(b, row);
                say(
                    &format!("reopen{row}"),
                    format!(
                        "{rc} {} {}",
                        sqlite3_blob_bytes(b),
                        text(sqlite3_errmsg(db))
                    ),
                );
            }
            say(
                "read_after_failure",
                sqlite3_blob_read(b, v.as_mut_ptr().cast(), 1, 0),
            );
            say("reopen_after_failure", sqlite3_blob_reopen(b, 1));
            say("close", sqlite3_blob_close(b));
        }
        "snprintf_sizes" => {
            for n in [0usize, 1, 2, 3, 7, 8, 20] {
                let mut v = [b'#'; 24];
                sqlite3_snprintf(
                    n as c_int,
                    v.as_mut_ptr().cast(),
                    c"%s-%lld-%s".as_ptr(),
                    c"ab".as_ptr(),
                    42i64,
                    c"\xc3\xa9z".as_ptr(),
                );
                say(&format!("n{n}"), format!("{:?}", &v[..n]));
            }
        }

        "deserialize_results" => {
            let img = image(dir);
            for flags in [0u32, 2, 4] {
                let db = open(":memory:");
                say(&format!("flags{flags}"), deser(db, "main", &img, flags));
                say("count", q(db, "SELECT count(*) FROM t"));
                say("small", q(db, "INSERT INTO t VALUES(3,'z')"));
                say("large", q(db, "INSERT INTO t VALUES(4,zeroblob(100000))"));
                say("after", q(db, "SELECT count(*) FROM t"));
                say("again", deser(db, "main", &img, flags));
                say("count", q(db, "SELECT count(*) FROM t"));
                say("schema", deser(db, "nope", &img, flags));
                err(db);
                say("begin", q(db, "BEGIN"));
                say("read", q(db, "SELECT count(*) FROM t"));
                say("in_transaction", deser(db, "main", &img, flags));
                err(db);
                say("commit", q(db, "COMMIT"));
                say("check", q(db, "PRAGMA integrity_check"));
                say("garbage", deser(db, "main", &[7u8; 4096], flags));
                say("count", q(db, "SELECT count(*) FROM t"));
                say("close", sqlite3_close(db));
            }
        }
        "deserialize_memory" => {
            let mut img = image(dir);
            img.resize(1 << 20, 0);
            let _ = open(":memory:");
            for how in ["close", "zombie", "twice", "refused"] {
                let base = sqlite3_memory_used();
                for _ in 0..20 {
                    let db = open(":memory:");
                    let schema = if how == "refused" { "nope" } else { "main" };
                    deser(db, schema, &img, 0);
                    if how == "twice" {
                        deser(db, schema, &img, 0);
                    }
                    if how == "zombie" {
                        let st = prep(db, "SELECT 1");
                        sqlite3_close_v2(db);
                        sqlite3_finalize(st);
                    } else {
                        sqlite3_close(db);
                    }
                }
                say(
                    how,
                    if sqlite3_memory_used() - base > 5 << 20 {
                        "grows"
                    } else {
                        "steady"
                    },
                );
            }
        }

        "changeset_memory" => {
            let db = open(":memory:");
            assert_eq!(exec(db, "CREATE TABLE t(a INTEGER PRIMARY KEY, b);"), 0);
            let mut c = changeset(
                db,
                "INSERT INTO t VALUES(1,zeroblob(200000)),(2,zeroblob(200000));",
            );
            let base = sqlite3_memory_used();
            for _ in 0..30 {
                let mut it: P = ptr::null_mut();
                assert_eq!(
                    sqlite3changeset_start(&mut it, c.len() as c_int, c.as_mut_ptr().cast()),
                    0
                );
                assert_eq!(sqlite3changeset_next(it), 100);
                assert_eq!(sqlite3changeset_finalize(it), 0);
            }
            say(
                "iterate",
                if sqlite3_memory_used() - base > 2 << 20 {
                    "grows"
                } else {
                    "steady"
                },
            );
            let base = sqlite3_memory_used();
            for _ in 0..30 {
                let mut n = 0;
                let mut inv: P = ptr::null_mut();
                assert_eq!(
                    sqlite3changeset_invert(c.len() as c_int, c.as_ptr().cast(), &mut n, &mut inv),
                    0
                );
                let mut m = 0;
                let mut cat: P = ptr::null_mut();
                assert_eq!(
                    sqlite3changeset_concat(
                        c.len() as c_int,
                        c.as_mut_ptr().cast(),
                        n,
                        inv,
                        &mut m,
                        &mut cat
                    ),
                    0
                );
                COUNT.store((n as i64) * 1_000_000 + m as i64, Ordering::SeqCst);
                sqlite3_free(inv);
                sqlite3_free(cat);
            }
            say("sizes", COUNT.load(Ordering::SeqCst));
            say(
                "invert_concat",
                if sqlite3_memory_used() - base > 2 << 20 {
                    "grows"
                } else {
                    "steady"
                },
            );
        }
        "changeset_truncated" => {
            let db = open(":memory:");
            assert_eq!(exec(db, "CREATE TABLE t(a INTEGER PRIMARY KEY, b);"), 0);
            let c = changeset(db, "INSERT INTO t VALUES(1,'hello'),(2,2.5);");
            say("len", c.len());
            for n in 0..=c.len() {
                let mut part = c[..n].to_vec();
                part.reserve(1);
                let mut it: P = ptr::null_mut();
                let mut r = format!(
                    "{}",
                    sqlite3changeset_start(&mut it, n as c_int, part.as_mut_ptr().cast())
                );
                loop {
                    let rc = sqlite3changeset_next(it);
                    r.push_str(&format!(" {rc}"));
                    if rc != 100 {
                        break;
                    }
                }
                r.push_str(&format!(" fin {}", sqlite3changeset_finalize(it)));
                let (mut m, mut p) = (0, ptr::null_mut());
                r.push_str(&format!(
                    " inv {}",
                    sqlite3changeset_invert(n as c_int, part.as_ptr().cast(), &mut m, &mut p)
                ));
                sqlite3_free(p);
                say(&format!("n{n}"), r);
            }
        }
        "changeset_apply_conflicts" => {
            let src = open(":memory:");
            assert_eq!(exec(src, "CREATE TABLE t(a INTEGER PRIMARY KEY, b);"), 0);
            let mut c = changeset(src, "INSERT INTO t VALUES(1,'new'),(2,'two');");
            for answer in [0usize, 1, 2, 77] {
                let db = open(":memory:");
                assert_eq!(
                    exec(
                        db,
                        "CREATE TABLE t(a INTEGER PRIMARY KEY, b); INSERT INTO t VALUES(1,'old');"
                    ),
                    0
                );
                let rc = sqlite3changeset_apply(
                    db,
                    c.len() as c_int,
                    c.as_mut_ptr().cast(),
                    None,
                    Some(conflict),
                    answer as P,
                );
                say(
                    &format!("answer{answer}"),
                    format!(
                        "{rc} {} {}",
                        take_log(),
                        q(db, "SELECT * FROM t ORDER BY a")
                    ),
                );
                say("close", sqlite3_close(db));
            }
        }

        "interrupt_sequence" => {
            let db = open(":memory:");
            let st = prep(db, "SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3");
            sqlite3_interrupt(db);
            say("flag_idle", sqlite3_is_interrupted(db));
            say("first", sqlite3_step(st));
            say("flag_running", sqlite3_is_interrupted(db));
            let other = prep(db, "SELECT 4 UNION ALL SELECT 5");
            say("other", sqlite3_step(other));
            sqlite3_interrupt(db);
            say("flag_set", sqlite3_is_interrupted(db));
            say("second", sqlite3_step(st));
            say("new_while_set", q(db, "SELECT 6"));
            say("other", sqlite3_step(other));
            say("flag_end", sqlite3_is_interrupted(db));
            say("reset", sqlite3_reset(st));
            say("again", sqlite3_step(st));
            sqlite3_finalize(st);
            sqlite3_finalize(other);
            say("after", q(db, "SELECT 7"));
        }
        "udf_calls_api" => {
            let db = open(":memory:");
            assert_eq!(
                exec(db, "CREATE TABLE t(a); INSERT INTO t VALUES(1),(2);"),
                0
            );
            assert_eq!(
                sqlite3_create_function_v2(
                    db,
                    c"f_api".as_ptr(),
                    0,
                    1,
                    db,
                    Some(f_api),
                    None,
                    None,
                    None
                ),
                0
            );
            say("run", q(db, "SELECT f_api(), a FROM t LIMIT 1"));
            say("log", take_log());
            err(db);
            say("close", sqlite3_close(db));
        }
        "commit_hook_replaces_itself" => {
            let db = open(":memory:");
            sqlite3_commit_hook(db, Some(commit_first), db);
            for i in 0..3 {
                say(
                    &format!("commit{i}"),
                    exec(
                        db,
                        "CREATE TABLE IF NOT EXISTS t(a); INSERT INTO t VALUES(1);",
                    ),
                );
                say("log", take_log());
            }
            say("close", sqlite3_close(db));
        }
        "control_utf16_blob_as_text" => {
            // A blob read as text and as a blob keeps its bytes in a UTF-16 database.
            let db = open(":memory:");
            assert_eq!(exec(db, "PRAGMA encoding='UTF-16le'; CREATE TABLE t(a); INSERT INTO t VALUES(x'c3a9ff41');"), 0);
            let st = prep(db, "SELECT a, 'aé' FROM t");
            say("step", sqlite3_step(st));
            for i in 0..2 {
                let p = sqlite3_column_blob(st, i) as *const u8;
                let n = sqlite3_column_bytes(st, i) as usize;
                say("bytes", format!("{:?}", std::slice::from_raw_parts(p, n)));
            }
            sqlite3_finalize(st);
        }
        _ => {
            eprintln!("unknown case {case}");
            std::process::exit(2);
        }
    }
}
