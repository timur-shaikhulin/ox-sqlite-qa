//! What ox/ does, through SQLite's C API.
use libsqlite3_sys::*;
use std::ffi::{c_int, c_void, CStr, CString};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Mutex;

static OUT: Mutex<String> = Mutex::new(String::new());
static FREED: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn positions(x: *const Fts5ExtensionApi, f: *mut Fts5Context, _: *mut sqlite3_context, _: c_int, _: *mut *mut sqlite3_value) {
    let x = &*x;
    let mut it: Fts5PhraseIter = std::mem::zeroed();
    let (mut col, mut off) = (0, 0);
    let mut s = String::new();
    x.xPhraseFirst.unwrap()(f, 0, &mut it, &mut col, &mut off);
    while col >= 0 {
        s += &format!(" {col}.{off}");
        x.xPhraseNext.unwrap()(f, &mut it, &mut col, &mut off);
    }
    OUT.lock().unwrap().push_str(&s);
}

unsafe extern "C" fn columns(x: *const Fts5ExtensionApi, f: *mut Fts5Context, _: *mut sqlite3_context, _: c_int, _: *mut *mut sqlite3_value) {
    let x = &*x;
    let mut it: Fts5PhraseIter = std::mem::zeroed();
    let mut col = 0;
    let mut s = String::new();
    x.xPhraseFirstColumn.unwrap()(f, 0, &mut it, &mut col);
    while col >= 0 {
        s += &format!(" {col}");
        x.xPhraseNextColumn.unwrap()(f, &mut it, &mut col);
    }
    OUT.lock().unwrap().push_str(&s);
}

unsafe extern "C" fn free_it(p: *mut c_void) {
    drop(Box::from_raw(p as *mut i32));
    FREED.fetch_add(1, SeqCst);
}

/// For each row: the value of the row before, and a new one in its place.
unsafe fn keep(x: *const Fts5ExtensionApi, f: *mut Fts5Context, clear: c_int) {
    let x = &*x;
    let p = x.xGetAuxdata.unwrap()(f, clear) as *mut i32;
    let before = if p.is_null() { 0 } else { *p };
    OUT.lock().unwrap().push_str(&if p.is_null() { " none".to_string() } else { format!(" {before}") });
    if clear == 1 && !p.is_null() {
        free_it(p.cast());
    }
    x.xSetAuxdata.unwrap()(f, Box::into_raw(Box::new(before + 1)).cast(), Some(free_it));
}
unsafe extern "C" fn keep0(x: *const Fts5ExtensionApi, f: *mut Fts5Context, _: *mut sqlite3_context, _: c_int, _: *mut *mut sqlite3_value) {
    keep(x, f, 0)
}
unsafe extern "C" fn keep1(x: *const Fts5ExtensionApi, f: *mut Fts5Context, _: *mut sqlite3_context, _: c_int, _: *mut *mut sqlite3_value) {
    keep(x, f, 1)
}

/// The same with a block of the library's memory, as C programs do it.
unsafe extern "C" fn keep_block(x: *const Fts5ExtensionApi, f: *mut Fts5Context, _: *mut sqlite3_context, _: c_int, _: *mut *mut sqlite3_value) {
    let x = &*x;
    let mut p = x.xGetAuxdata.unwrap()(f, 0) as *mut u8;
    if p.is_null() {
        p = sqlite3_malloc(1).cast();
        *p = 0;
        x.xSetAuxdata.unwrap()(f, p.cast(), Some(sqlite3_free));
    }
    *p += 1;
    OUT.lock().unwrap().push_str(&format!(" {}", *p));
}

unsafe fn exec(d: *mut sqlite3, sql: &str) {
    let sql = CString::new(sql).unwrap();
    let r = sqlite3_exec(d, sql.as_ptr(), None, null_mut(), null_mut());
    assert_eq!(r, 0, "{:?}", CStr::from_ptr(sqlite3_errmsg(d)));
}

fn main() {
    unsafe {
        for detail in ["full", "column"] {
            let mut d = null_mut();
            assert_eq!(sqlite3_open(c":memory:".as_ptr(), &mut d), 0);
            let mut api: *mut fts5_api = null_mut();
            let mut st = null_mut();
            assert_eq!(sqlite3_prepare_v2(d, c"SELECT fts5(?1)".as_ptr(), -1, &mut st, null_mut()), 0);
            sqlite3_bind_pointer(st, 1, (&mut api as *mut *mut fts5_api).cast(), c"fts5_api_ptr".as_ptr(), None);
            sqlite3_step(st);
            sqlite3_finalize(st);
            let make = (*api).xCreateFunction.unwrap();
            for (name, f) in [
                (c"positions", positions as unsafe extern "C" fn(_, _, _, _, _)),
                (c"columns", columns),
                (c"keep0", keep0),
                (c"keep1", keep1),
                (c"keep_block", keep_block),
            ] {
                assert_eq!(make(api, name.as_ptr(), null_mut(), Some(f), None), 0);
            }
            exec(d, &format!("CREATE VIRTUAL TABLE t USING fts5(p, q, r, s, detail={detail});
                INSERT INTO t VALUES ('no', 'x a b x c x', 'd x x', 'x');
                CREATE VIRTUAL TABLE u USING fts5(p); INSERT INTO u VALUES ('x'), ('x'), ('x');"));
            let say = |case: &str| println!("{case}\t{}", std::mem::take(&mut *OUT.lock().unwrap()).trim());
            if detail == "full" {
                let mut st = null_mut();
                let sql = c"SELECT highlight(t, 1, '[', ']') || ' ' || round(bm25(t), 3) FROM t WHERE t MATCH 'x'";
                assert_eq!(sqlite3_prepare_v2(d, sql.as_ptr(), -1, &mut st, null_mut()), 0);
                assert_eq!(sqlite3_step(st), SQLITE_ROW);
                OUT.lock().unwrap().push_str(&CStr::from_ptr(sqlite3_column_text(st, 0).cast()).to_string_lossy());
                sqlite3_finalize(st);
                say("control_builtin_functions");
                exec(d, "SELECT positions(t) FROM t WHERE t MATCH 'x'");
                say("phrase_next");
            }
            exec(d, "SELECT columns(t) FROM t WHERE t MATCH 'x'");
            say(&format!("phrase_next_column_detail_{detail}"));
            if detail == "full" {
                exec(d, "SELECT keep_block(u) FROM u WHERE u MATCH 'x'");
                say("auxdata_library_memory");
                for clear in [0, 1] {
                    FREED.store(0, SeqCst);
                    exec(d, &format!("SELECT keep{clear}(u) FROM u WHERE u MATCH 'x'"));
                    if clear == 1 {
                        say("auxdata_read_back");
                    }
                    OUT.lock().unwrap().clear();
                    println!("auxdata_freed_with_clear_{clear}\t{} of 3 after the query", FREED.load(SeqCst));
                }
            }
            sqlite3_close(d);
        }
    }
}
