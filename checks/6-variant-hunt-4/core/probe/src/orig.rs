// The original, through its C API.
use crate::{say, Engine, Held};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::ptr;

type P = *mut c_void;
type S = *const c_char;
type Xfunc = extern "C" fn(P, c_int, *mut P);
type Xfinal = extern "C" fn(P);
type Destroy = extern "C" fn(P);
type Entry = extern "C" fn(P, *mut *mut c_char, *const c_void) -> c_int;

extern "C" {
    fn sqlite3_open(f: S, db: *mut P) -> c_int;
    fn sqlite3_close(db: P) -> c_int;
    fn sqlite3_exec(db: P, sql: S, cb: *const c_void, arg: P, err: *mut *mut c_char) -> c_int;
    fn sqlite3_errmsg(db: P) -> S;
    fn sqlite3_prepare_v2(db: P, sql: S, n: c_int, st: *mut P, tail: *mut S) -> c_int;
    fn sqlite3_step(st: P) -> c_int;
    fn sqlite3_reset(st: P) -> c_int;
    fn sqlite3_finalize(st: P) -> c_int;
    fn sqlite3_clear_bindings(st: P) -> c_int;
    fn sqlite3_column_count(st: P) -> c_int;
    fn sqlite3_column_type(st: P, i: c_int) -> c_int;
    fn sqlite3_column_double(st: P, i: c_int) -> f64;
    fn sqlite3_column_text(st: P, i: c_int) -> S;
    fn sqlite3_bind_double(st: P, i: c_int, v: f64) -> c_int;
    fn sqlite3_bind_pointer(st: P, i: c_int, p: P, t: S, d: Option<Destroy>) -> c_int;
    fn sqlite3_malloc64(n: u64) -> P;
    fn sqlite3_free(p: P);
    fn sqlite3_memory_used() -> i64;
    fn sqlite3_hard_heap_limit64(n: i64) -> i64;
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
    fn sqlite3_create_function16(
        db: P,
        name: *const u16,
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
    fn sqlite3_create_module_v2(
        db: P,
        name: S,
        m: *const Module,
        app: P,
        d: Option<Destroy>,
    ) -> c_int;
    fn sqlite3_drop_modules(db: P, keep: *const S) -> c_int;
    fn sqlite3_declare_vtab(db: P, sql: S) -> c_int;
    fn sqlite3_rtree_geometry_callback(
        db: P,
        name: S,
        f: Option<extern "C" fn(P, c_int, *mut f64, *mut c_int) -> c_int>,
        app: P,
    ) -> c_int;
    fn sqlite3_rtree_query_callback(
        db: P,
        name: S,
        f: Option<extern "C" fn(*mut QueryInfo) -> c_int>,
        app: P,
        d: Option<Destroy>,
    ) -> c_int;
    fn sqlite3_set_clientdata(db: P, name: S, p: P, d: Option<Destroy>) -> c_int;
    fn sqlite3_get_clientdata(db: P, name: S) -> P;
    fn sqlite3_set_auxdata(c: P, i: c_int, p: P, d: Option<Destroy>);
    fn sqlite3_get_auxdata(c: P, i: c_int) -> P;
    fn sqlite3_result_pointer(c: P, p: P, t: S, d: Option<Destroy>);
    fn sqlite3_value_pointer(v: P, t: S) -> P;
    fn sqlite3_value_int(v: P) -> c_int;
    fn sqlite3_result_int(c: P, v: c_int);
    fn sqlite3_user_data(c: P) -> P;
    fn sqlite3_aggregate_context(c: P, n: c_int) -> P;
    fn sqlite3_autovacuum_pages(
        db: P,
        f: Option<extern "C" fn(P, S, u32, u32, u32) -> u32>,
        app: P,
        d: Option<Destroy>,
    ) -> c_int;
    fn sqlite3_preupdate_hook(
        db: P,
        f: Option<extern "C" fn(P, P, c_int, S, S, i64, i64)>,
        a: P,
    ) -> P;
    fn sqlite3_auto_extension(f: Option<Entry>) -> c_int;
    fn sqlite3_cancel_auto_extension(f: Option<Entry>) -> c_int;
    fn sqlite3_reset_auto_extension();
}

fn cs(s: &str) -> CString {
    CString::new(s).unwrap()
}
unsafe fn text(p: S) -> String {
    if p.is_null() {
        "NULL".into()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}
fn held(v: i32) -> P {
    Box::into_raw(Box::new(Held::new(v))).cast()
}
extern "C" fn drop_held(p: P) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p.cast::<Held>()) });
    }
}
unsafe fn number(p: P) -> i32 {
    (*p.cast::<Held>()).0
}
/// A number as the callback's parameter, where C has no destructor for it.
fn plain(v: i32) -> P {
    v as usize as P
}

// ---- functions

extern "C" fn answer_plain(c: P, _n: c_int, _v: *mut P) {
    unsafe { sqlite3_result_int(c, sqlite3_user_data(c) as usize as c_int) }
}
extern "C" fn answer_held(c: P, _n: c_int, _v: *mut P) {
    unsafe { sqlite3_result_int(c, number(sqlite3_user_data(c))) }
}
extern "C" fn w_step(c: P, _n: c_int, v: *mut P) {
    unsafe {
        let sum = sqlite3_aggregate_context(c, 4).cast::<i32>();
        *sum += sqlite3_value_int(*v);
    }
}
extern "C" fn w_inverse(c: P, _n: c_int, v: *mut P) {
    unsafe {
        let sum = sqlite3_aggregate_context(c, 4).cast::<i32>();
        *sum -= sqlite3_value_int(*v);
    }
}
extern "C" fn w_value(c: P) {
    unsafe {
        let sum = sqlite3_aggregate_context(c, 4).cast::<i32>();
        sqlite3_result_int(c, *sum + number(sqlite3_user_data(c)));
    }
}

const KIND: S = c"held".as_ptr();
const OTHER: S = c"other".as_ptr();

/// aux(i, x, v): the value kept for parameter i, or "kept now": -v
extern "C" fn aux(c: P, _n: c_int, v: *mut P) {
    unsafe {
        let i = sqlite3_value_int(*v);
        let p = sqlite3_get_auxdata(c, i);
        if p.is_null() {
            let new = sqlite3_value_int(*v.add(2));
            sqlite3_set_auxdata(c, i, held(new), Some(drop_held));
            sqlite3_result_int(c, -new);
        } else {
            sqlite3_result_int(c, number(p));
        }
    }
}
/// aux_two(i, x): keeps 1, then 2 in its place, and says what it then finds
extern "C" fn aux_two(c: P, _n: c_int, v: *mut P) {
    unsafe {
        let i = sqlite3_value_int(*v);
        sqlite3_set_auxdata(c, i, held(1), Some(drop_held));
        sqlite3_set_auxdata(c, i, held(2), Some(drop_held));
        let p = sqlite3_get_auxdata(c, i);
        sqlite3_result_int(c, if p.is_null() { -1 } else { number(p) });
    }
}
extern "C" fn boxed(c: P, _n: c_int, v: *mut P) {
    unsafe { sqlite3_result_pointer(c, held(sqlite3_value_int(*v)), KIND, Some(drop_held)) }
}
unsafe fn unboxed(c: P, v: P, kind: S) {
    let p = sqlite3_value_pointer(v, kind);
    sqlite3_result_int(c, if p.is_null() { -1 } else { number(p) });
}
extern "C" fn unbox(c: P, _n: c_int, v: *mut P) {
    unsafe { unboxed(c, *v, KIND) }
}
extern "C" fn unbox_other(c: P, _n: c_int, v: *mut P) {
    unsafe { unboxed(c, *v, OTHER) }
}

// ---- rtree (sqlite3rtree.h)

#[repr(C)]
struct QueryInfo {
    context: P,
    n_param: c_int,
    param: *mut f64,
    user: P,
    del_user: Option<Destroy>,
    coord: *mut f64,
    queue: *mut u32,
    n_coord: c_int,
    level: c_int,
    max_level: c_int,
    rowid: i64,
    parent_score: f64,
    parent_within: c_int,
    within: c_int,
    score: f64,
}
extern "C" fn every_box(_g: P, _n: c_int, _c: *mut f64, res: *mut c_int) -> c_int {
    unsafe { *res = 1 };
    0
}
/// Fully within; at the leaves only those whose start is over the number.
extern "C" fn query_box(q: *mut QueryInfo) -> c_int {
    unsafe {
        let v = number((*q).context);
        let within = (*q).level > 0 || *(*q).coord >= f64::from(v);
        (*q).within = if within { 1 } else { 0 };
        (*q).score = 1.0;
    }
    0
}

// ---- a module of one row

#[repr(C)]
struct Module {
    version: c_int,
    create: Option<extern "C" fn(P, P, c_int, *const S, *mut *mut Vtab, *mut *mut c_char) -> c_int>,
    connect:
        Option<extern "C" fn(P, P, c_int, *const S, *mut *mut Vtab, *mut *mut c_char) -> c_int>,
    best_index: Option<extern "C" fn(*mut Vtab, P) -> c_int>,
    disconnect: Option<extern "C" fn(*mut Vtab) -> c_int>,
    destroy: Option<extern "C" fn(*mut Vtab) -> c_int>,
    open: Option<extern "C" fn(*mut Vtab, *mut *mut Cursor) -> c_int>,
    close: Option<extern "C" fn(*mut Cursor) -> c_int>,
    filter: Option<extern "C" fn(*mut Cursor, c_int, S, c_int, *mut P) -> c_int>,
    next: Option<extern "C" fn(*mut Cursor) -> c_int>,
    eof: Option<extern "C" fn(*mut Cursor) -> c_int>,
    column: Option<extern "C" fn(*mut Cursor, P, c_int) -> c_int>,
    rowid: Option<extern "C" fn(*mut Cursor, *mut i64) -> c_int>,
    // xUpdate, xBegin, xSync, xCommit, xRollback, xFindFunction, xRename,
    // xSavepoint, xRelease, xRollbackTo, xShadowName, xIntegrity
    none: [usize; 12],
}
#[repr(C)]
struct Vtab {
    module: P,
    n_ref: c_int,
    err: *mut c_char,
    value: i32,
}
#[repr(C)]
struct Cursor {
    vtab: *mut Vtab,
    row: i64,
}
extern "C" fn m_connect(
    db: P,
    app: P,
    _n: c_int,
    _v: *const S,
    out: *mut *mut Vtab,
    _e: *mut *mut c_char,
) -> c_int {
    unsafe {
        let rc = sqlite3_declare_vtab(db, c"CREATE TABLE x(v INTEGER)".as_ptr());
        if rc == 0 {
            *out = Box::into_raw(Box::new(Vtab {
                module: ptr::null_mut(),
                n_ref: 0,
                err: ptr::null_mut(),
                value: number(app),
            }));
        }
        rc
    }
}
extern "C" fn m_disconnect(t: *mut Vtab) -> c_int {
    drop(unsafe { Box::from_raw(t) });
    0
}
extern "C" fn m_best_index(_t: *mut Vtab, _i: P) -> c_int {
    0
}
extern "C" fn m_open(t: *mut Vtab, out: *mut *mut Cursor) -> c_int {
    unsafe { *out = Box::into_raw(Box::new(Cursor { vtab: t, row: 0 })) };
    0
}
extern "C" fn m_close(c: *mut Cursor) -> c_int {
    drop(unsafe { Box::from_raw(c) });
    0
}
extern "C" fn m_filter(c: *mut Cursor, _i: c_int, _s: S, _n: c_int, _v: *mut P) -> c_int {
    unsafe { (*c).row = 0 };
    0
}
extern "C" fn m_next(c: *mut Cursor) -> c_int {
    unsafe { (*c).row += 1 };
    0
}
extern "C" fn m_eof(c: *mut Cursor) -> c_int {
    unsafe { ((*c).row > 0) as c_int }
}
extern "C" fn m_column(c: *mut Cursor, ctx: P, _i: c_int) -> c_int {
    unsafe { sqlite3_result_int(ctx, (*(*c).vtab).value) };
    0
}
extern "C" fn m_rowid(c: *mut Cursor, out: *mut i64) -> c_int {
    unsafe { *out = (*c).row };
    0
}
const fn module(creates: bool) -> Module {
    Module {
        version: 1,
        create: if creates { Some(m_connect) } else { None },
        connect: Some(m_connect),
        best_index: Some(m_best_index),
        disconnect: Some(m_disconnect),
        destroy: if creates { Some(m_disconnect) } else { None },
        open: Some(m_open),
        close: Some(m_close),
        filter: Some(m_filter),
        next: Some(m_next),
        eof: Some(m_eof),
        column: Some(m_column),
        rowid: Some(m_rowid),
        none: [0; 12],
    }
}
static ALONE: Module = module(false);
static BOTH: Module = module(true);

// ---- hooks and extensions

extern "C" fn some_pages(app: P, schema: S, size: u32, free: u32, page: u32) -> u32 {
    let v = unsafe { number(app) } as u32;
    let schema = unsafe { text(schema) };
    say("asked", format!("{schema} {size} {free} {page}"));
    free.min(v)
}
extern "C" fn first_hook(_a: P, db: P, op: c_int, _d: S, t: S, old: i64, new: i64) {
    unsafe {
        say("first", format!("{op} {} {old} {new}", text(t)));
        // (the count of the second one's rows starts at 0)
        SECOND.store(0, std::sync::atomic::Ordering::SeqCst);
        sqlite3_preupdate_hook(db, Some(second_hook), ptr::null_mut());
    }
}
static SECOND: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
extern "C" fn second_hook(_a: P, db: P, op: c_int, _d: S, t: S, old: i64, new: i64) {
    unsafe {
        say("second", format!("{op} {} {old} {new}", text(t)));
        if SECOND.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1 {
            sqlite3_preupdate_hook(db, None, ptr::null_mut());
        }
    }
}
extern "C" fn ext_a(_db: P, _e: *mut *mut c_char, _x: *const c_void) -> c_int {
    unsafe {
        say("a: cancel", sqlite3_cancel_auto_extension(Some(ext_a)));
        say("a: register b", sqlite3_auto_extension(Some(ext_b)));
    }
    0
}
extern "C" fn ext_b(db: P, _e: *mut *mut c_char, _x: *const c_void) -> c_int {
    let f = Some(answer_plain as Xfunc);
    unsafe { sqlite3_create_function(db, c"b".as_ptr(), 0, 1, plain(2), f, None, None) }
}
extern "C" fn ext_n(_db: P, _e: *mut *mut c_char, _x: *const c_void) -> c_int {
    unsafe {
        say("n: cancel", sqlite3_cancel_auto_extension(Some(ext_n)));
        let mut db: P = ptr::null_mut();
        say("n: open", sqlite3_open(c":memory:".as_ptr(), &mut db));
        say("n: close", sqlite3_close(db));
    }
    0
}
extern "C" fn ext_r(_db: P, _e: *mut *mut c_char, _x: *const c_void) -> c_int {
    say("r", "reset");
    unsafe { sqlite3_reset_auto_extension() };
    0
}

// ---- fts5 (fts5.h)

#[repr(C)]
pub struct Fts5Api {
    version: c_int,
    create_tokenizer: extern "C" fn(*mut Fts5Api, S, P, *mut Tokenizer, Option<Destroy>) -> c_int,
    find_tokenizer: P,
    create_function: extern "C" fn(*mut Fts5Api, S, P, Aux, Option<Destroy>) -> c_int,
    create_tokenizer_v2:
        extern "C" fn(*mut Fts5Api, S, P, *mut TokenizerV2, Option<Destroy>) -> c_int,
    find_tokenizer_v2: P,
}
type Aux = extern "C" fn(P, P, P, c_int, *mut P);
type Create = extern "C" fn(P, *mut S, c_int, *mut P) -> c_int;
#[repr(C)]
struct Tokenizer {
    create: Option<Create>,
    delete: Option<extern "C" fn(P)>,
    tokenize: Option<extern "C" fn(P, P, c_int, S, c_int, P) -> c_int>,
}
#[repr(C)]
struct TokenizerV2 {
    version: c_int,
    create: Option<Create>,
    delete: Option<extern "C" fn(P)>,
    tokenize: Option<extern "C" fn(P, P, c_int, S, c_int, S, c_int, P) -> c_int>,
}
extern "C" fn t_create(_a: P, _v: *mut S, _n: c_int, _o: *mut P) -> c_int {
    1
}
extern "C" fn t_delete(_t: P) {}
extern "C" fn t_tokenize(_t: P, _c: P, _f: c_int, _s: S, _n: c_int, _x: P) -> c_int {
    0
}
extern "C" fn t_tokenize_v2(
    _t: P,
    _c: P,
    _f: c_int,
    _s: S,
    _n: c_int,
    _l: S,
    _nl: c_int,
    _x: P,
) -> c_int {
    0
}
extern "C" fn f_aux(_a: P, _f: P, c: P, _n: c_int, _v: *mut P) {
    unsafe { sqlite3_result_int(c, 42) }
}

pub struct Orig;

impl Engine for Orig {
    type Db = P;
    type St = P;
    type Fts = *mut Fts5Api;
    type Block = P;
    fn new() -> Self {
        Orig
    }
    fn open(&mut self) -> P {
        let mut db: P = ptr::null_mut();
        assert_eq!(unsafe { sqlite3_open(c":memory:".as_ptr(), &mut db) }, 0);
        db
    }
    fn close(&mut self, db: P) -> i32 {
        unsafe { sqlite3_close(db) }
    }
    fn exec(&mut self, db: P, sql: &str) -> i32 {
        let s = cs(sql);
        let none = ptr::null_mut();
        unsafe { sqlite3_exec(db, s.as_ptr(), ptr::null(), none, ptr::null_mut()) }
    }
    fn errmsg(&mut self, db: P) -> String {
        unsafe { text(sqlite3_errmsg(db)) }
    }
    fn prepare(&mut self, db: P, sql: &str) -> Result<P, i32> {
        let s = cs(sql);
        let mut st: P = ptr::null_mut();
        match unsafe { sqlite3_prepare_v2(db, s.as_ptr(), -1, &mut st, ptr::null_mut()) } {
            0 => Ok(st),
            rc => Err(rc),
        }
    }
    fn step(&mut self, st: P) -> i32 {
        unsafe { sqlite3_step(st) }
    }
    fn columns(&mut self, st: P) -> i32 {
        unsafe { sqlite3_column_count(st) }
    }
    fn column(&mut self, st: P, i: i32) -> String {
        unsafe { text(sqlite3_column_text(st, i)) }
    }
    fn real(&mut self, st: P) -> Option<u64> {
        unsafe { (sqlite3_column_type(st, 0) == 2).then(|| sqlite3_column_double(st, 0).to_bits()) }
    }
    fn bind_real(&mut self, st: P, i: i32, v: f64) {
        assert_eq!(unsafe { sqlite3_bind_double(st, i, v) }, 0);
    }
    fn bind_held(&mut self, st: P, i: i32, v: i32) -> i32 {
        unsafe { sqlite3_bind_pointer(st, i, held(v), KIND, Some(drop_held)) }
    }
    fn clear(&mut self, st: P) -> i32 {
        unsafe { sqlite3_clear_bindings(st) }
    }
    fn reset(&mut self, st: P) -> i32 {
        unsafe { sqlite3_reset(st) }
    }
    fn finalize(&mut self, st: P) -> i32 {
        unsafe { sqlite3_finalize(st) }
    }
    fn malloc(&mut self, n: u64) -> Option<P> {
        let p = unsafe { sqlite3_malloc64(n) };
        (!p.is_null()).then_some(p)
    }
    fn free(&mut self, p: P) {
        unsafe { sqlite3_free(p) }
    }
    fn fill(&mut self, p: P, n: usize, with: u8) {
        unsafe { ptr::write_bytes(p.cast::<u8>(), with, n) }
    }
    fn used(&mut self) -> i64 {
        unsafe { sqlite3_memory_used() }
    }
    fn limit(&mut self, n: i64) {
        unsafe { sqlite3_hard_heap_limit64(n) };
    }

    fn function(&mut self, db: P, name: &str, enc: i32, v: i32) -> i32 {
        let (n, f) = (cs(name), Some(answer_plain as Xfunc));
        unsafe { sqlite3_create_function(db, n.as_ptr(), 0, enc, plain(v), f, None, None) }
    }
    fn function16(&mut self, db: P, name: &str, enc: i32, v: i32) -> i32 {
        let n: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let f = Some(answer_plain as Xfunc);
        unsafe { sqlite3_create_function16(db, n.as_ptr(), 0, enc, plain(v), f, None, None) }
    }
    fn function_v2(&mut self, db: P, name: &str, enc: i32, v: i32) -> i32 {
        let n = cs(name);
        unsafe {
            sqlite3_create_function_v2(
                db,
                n.as_ptr(),
                0,
                enc,
                held(v),
                Some(answer_held),
                None,
                None,
                Some(drop_held),
            )
        }
    }
    fn delete_function(&mut self, db: P, name: &str, enc: i32) -> i32 {
        let n = cs(name);
        // (w has one parameter, f has none)
        let args = (name == "w") as c_int;
        let app = ptr::null_mut();
        unsafe {
            sqlite3_create_function_v2(db, n.as_ptr(), args, enc, app, None, None, None, None)
        }
    }
    fn window(&mut self, db: P, name: &str, enc: i32, v: i32, whole: bool) -> i32 {
        let n = cs(name);
        unsafe {
            sqlite3_create_window_function(
                db,
                n.as_ptr(),
                1,
                enc,
                held(v),
                Some(w_step),
                Some(w_value),
                Some(w_value),
                if whole { Some(w_inverse) } else { None },
                Some(drop_held),
            )
        }
    }
    fn geometry(&mut self, db: P, name: &str) -> i32 {
        let n = cs(name);
        unsafe { sqlite3_rtree_geometry_callback(db, n.as_ptr(), Some(every_box), ptr::null_mut()) }
    }
    fn query(&mut self, db: P, name: &str, v: i32) -> i32 {
        let n = cs(name);
        unsafe {
            sqlite3_rtree_query_callback(db, n.as_ptr(), Some(query_box), held(v), Some(drop_held))
        }
    }
    fn module(&mut self, db: P, name: &str, v: i32, create: bool) -> i32 {
        let n = cs(name);
        let m: &'static Module = if create { &BOTH } else { &ALONE };
        unsafe { sqlite3_create_module_v2(db, n.as_ptr(), m, held(v), Some(drop_held)) }
    }
    fn drop_modules(&mut self, db: P, keep: Option<&[&str]>) -> i32 {
        match keep {
            None => unsafe { sqlite3_drop_modules(db, ptr::null()) },
            Some(k) => {
                let names: Vec<CString> = k.iter().map(|s| cs(s)).collect();
                let mut list: Vec<S> = names.iter().map(|s| s.as_ptr()).collect();
                list.push(ptr::null());
                unsafe { sqlite3_drop_modules(db, list.as_ptr()) }
            }
        }
    }
    fn set_data(&mut self, db: P, name: &str, v: Option<i32>) -> i32 {
        let n = cs(name);
        match v {
            Some(v) => unsafe { sqlite3_set_clientdata(db, n.as_ptr(), held(v), Some(drop_held)) },
            None => unsafe { sqlite3_set_clientdata(db, n.as_ptr(), ptr::null_mut(), None) },
        }
    }
    fn data(&mut self, db: P, name: &str) -> String {
        let n = cs(name);
        let p = unsafe { sqlite3_get_clientdata(db, n.as_ptr()) };
        if p.is_null() {
            "none".into()
        } else {
            unsafe { number(p) }.to_string()
        }
    }
    fn install(&mut self, db: P) {
        let all: [(&str, c_int, Xfunc); 5] = [
            ("aux", 3, aux),
            ("aux_two", 2, aux_two),
            ("box", 1, boxed),
            ("unbox", 1, unbox),
            ("unbox_other", 1, unbox_other),
        ];
        for (name, args, f) in all {
            let (n, app) = (cs(name), ptr::null_mut());
            let rc = unsafe {
                sqlite3_create_function(db, n.as_ptr(), args, 1, app, Some(f), None, None)
            };
            assert_eq!(rc, 0);
        }
    }
    fn autovacuum(&mut self, db: P, v: Option<i32>) -> i32 {
        match v {
            Some(v) => unsafe {
                sqlite3_autovacuum_pages(db, Some(some_pages), held(v), Some(drop_held))
            },
            None => unsafe { sqlite3_autovacuum_pages(db, None, ptr::null_mut(), None) },
        }
    }
    fn preupdate(&mut self, db: P) {
        unsafe { sqlite3_preupdate_hook(db, Some(first_hook), ptr::null_mut()) };
    }
    fn auto(&mut self, which: char) -> i32 {
        let f: Entry = match which {
            'a' => ext_a,
            'b' => ext_b,
            'n' => ext_n,
            _ => ext_r,
        };
        unsafe { sqlite3_auto_extension(Some(f)) }
    }
    fn auto_reset(&mut self) {
        unsafe { sqlite3_reset_auto_extension() }
    }
    fn fts5(&mut self, db: P) -> *mut Fts5Api {
        let mut api: *mut Fts5Api = ptr::null_mut();
        let st = self.prepare(db, "SELECT fts5(?1)").unwrap();
        unsafe {
            let place: *mut *mut Fts5Api = &mut api;
            sqlite3_bind_pointer(st, 1, place.cast(), c"fts5_api_ptr".as_ptr(), None);
            sqlite3_step(st);
            sqlite3_finalize(st);
        }
        assert!(!api.is_null());
        api
    }
    fn fts5_add(&mut self, api: *mut Fts5Api, kind: u8, name: &str) -> i32 {
        let (n, app) = (cs(name), ptr::null_mut());
        unsafe {
            match kind {
                0 => {
                    let mut t = Tokenizer {
                        create: Some(t_create),
                        delete: Some(t_delete),
                        tokenize: Some(t_tokenize),
                    };
                    ((*api).create_tokenizer)(api, n.as_ptr(), app, &mut t, None)
                }
                1 => {
                    let mut t = TokenizerV2 {
                        version: 2,
                        create: Some(t_create),
                        delete: Some(t_delete),
                        tokenize: Some(t_tokenize_v2),
                    };
                    ((*api).create_tokenizer_v2)(api, n.as_ptr(), app, &mut t, None)
                }
                _ => ((*api).create_function)(api, n.as_ptr(), app, f_aux, None),
            }
        }
    }
}
