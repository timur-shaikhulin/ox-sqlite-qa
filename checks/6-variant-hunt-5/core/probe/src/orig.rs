// The original, through its C API.
use crate::{esc, esc16, live, say, Api, Bind, Cb, Cmp, Fin, Fx, Held, Hook, Res, H};
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::ptr;
use std::sync::{Arc, Mutex};

type P = *mut c_void;
type S = *const c_char;
type Destroy = extern "C" fn(P);
type Xfunc = extern "C" fn(P, c_int, *mut P);
type Xfinal = extern "C" fn(P);
type Xexec = extern "C" fn(P, c_int, *mut *mut c_char, *mut *mut c_char) -> c_int;

extern "C" {
    fn sqlite3_open(f: S, db: *mut P) -> c_int;
    fn sqlite3_close(db: P) -> c_int;
    fn sqlite3_exec(db: P, sql: S, cb: Option<Xexec>, arg: P, err: *mut *mut c_char) -> c_int;
    fn sqlite3_errmsg(db: P) -> S;
    fn sqlite3_errmsg16(db: P) -> *const u16;
    fn sqlite3_errcode(db: P) -> c_int;
    fn sqlite3_extended_errcode(db: P) -> c_int;
    fn sqlite3_error_offset(db: P) -> c_int;
    fn sqlite3_set_errmsg(db: P, code: c_int, msg: S) -> c_int;
    fn sqlite3_errstr(rc: c_int) -> S;
    fn sqlite3_changes(db: P) -> c_int;
    fn sqlite3_total_changes(db: P) -> c_int;
    fn sqlite3_last_insert_rowid(db: P) -> i64;
    fn sqlite3_get_autocommit(db: P) -> c_int;
    fn sqlite3_interrupt(db: P);
    fn sqlite3_is_interrupted(db: P) -> c_int;
    fn sqlite3_txn_state(db: P, schema: S) -> c_int;
    fn sqlite3_db_name(db: P, n: c_int) -> S;
    fn sqlite3_db_readonly(db: P, name: S) -> c_int;
    fn sqlite3_limit(db: P, id: c_int, v: c_int) -> c_int;
    fn sqlite3_next_stmt(db: P, st: P) -> P;
    fn sqlite3_prepare_v2(db: P, sql: S, n: c_int, st: *mut P, tail: *mut S) -> c_int;
    fn sqlite3_prepare16_v2(db: P, sql: P, n: c_int, st: *mut P, tail: *mut P) -> c_int;
    fn sqlite3_step(st: P) -> c_int;
    fn sqlite3_reset(st: P) -> c_int;
    fn sqlite3_finalize(st: P) -> c_int;
    fn sqlite3_clear_bindings(st: P) -> c_int;
    fn sqlite3_transfer_bindings(from: P, to: P) -> c_int;
    fn sqlite3_stmt_explain(st: P, mode: c_int) -> c_int;
    fn sqlite3_stmt_isexplain(st: P) -> c_int;
    fn sqlite3_stmt_readonly(st: P) -> c_int;
    fn sqlite3_stmt_busy(st: P) -> c_int;
    fn sqlite3_sql(st: P) -> S;
    fn sqlite3_expanded_sql(st: P) -> *mut c_char;
    fn sqlite3_normalized_sql(st: P) -> S;
    fn sqlite3_bind_parameter_count(st: P) -> c_int;
    fn sqlite3_bind_parameter_name(st: P, i: c_int) -> S;
    fn sqlite3_bind_parameter_index(st: P, name: S) -> c_int;
    fn sqlite3_column_count(st: P) -> c_int;
    fn sqlite3_data_count(st: P) -> c_int;
    fn sqlite3_column_type(st: P, i: c_int) -> c_int;
    fn sqlite3_column_int(st: P, i: c_int) -> c_int;
    fn sqlite3_column_int64(st: P, i: c_int) -> i64;
    fn sqlite3_column_double(st: P, i: c_int) -> f64;
    fn sqlite3_column_text(st: P, i: c_int) -> S;
    fn sqlite3_column_text16(st: P, i: c_int) -> *const u16;
    fn sqlite3_column_blob(st: P, i: c_int) -> *const u8;
    fn sqlite3_column_bytes(st: P, i: c_int) -> c_int;
    fn sqlite3_column_bytes16(st: P, i: c_int) -> c_int;
    fn sqlite3_column_name(st: P, i: c_int) -> S;
    fn sqlite3_column_decltype(st: P, i: c_int) -> S;
    fn sqlite3_column_database_name(st: P, i: c_int) -> S;
    fn sqlite3_column_table_name(st: P, i: c_int) -> S;
    fn sqlite3_column_origin_name(st: P, i: c_int) -> S;
    fn sqlite3_bind_text(st: P, i: c_int, p: *const u8, n: c_int, d: isize) -> c_int;
    fn sqlite3_bind_text16(st: P, i: c_int, p: *const u8, n: c_int, d: isize) -> c_int;
    fn sqlite3_bind_text64(st: P, i: c_int, p: *const u8, n: u64, d: isize, enc: u8) -> c_int;
    fn sqlite3_bind_blob(st: P, i: c_int, p: *const u8, n: c_int, d: isize) -> c_int;
    fn sqlite3_bind_blob64(st: P, i: c_int, p: *const u8, n: u64, d: isize) -> c_int;
    fn sqlite3_bind_zeroblob(st: P, i: c_int, n: c_int) -> c_int;
    fn sqlite3_bind_zeroblob64(st: P, i: c_int, n: u64) -> c_int;
    fn sqlite3_bind_int64(st: P, i: c_int, v: i64) -> c_int;
    fn sqlite3_bind_double(st: P, i: c_int, v: f64) -> c_int;
    fn sqlite3_bind_null(st: P, i: c_int) -> c_int;
    fn sqlite3_bind_value(st: P, i: c_int, v: P) -> c_int;
    fn sqlite3_carray_bind(
        st: P,
        i: c_int,
        data: *const u8,
        n: c_int,
        flags: c_int,
        d: isize,
    ) -> c_int;
    fn sqlite3_value_type(v: P) -> c_int;
    fn sqlite3_value_numeric_type(v: P) -> c_int;
    fn sqlite3_value_int(v: P) -> c_int;
    fn sqlite3_value_int64(v: P) -> i64;
    fn sqlite3_value_double(v: P) -> f64;
    fn sqlite3_value_text(v: P) -> S;
    fn sqlite3_value_text16(v: P) -> *const u16;
    fn sqlite3_value_blob(v: P) -> *const u8;
    fn sqlite3_value_bytes(v: P) -> c_int;
    fn sqlite3_value_bytes16(v: P) -> c_int;
    fn sqlite3_value_encoding(v: P) -> c_int;
    fn sqlite3_value_subtype(v: P) -> u32;
    fn sqlite3_value_frombind(v: P) -> c_int;
    fn sqlite3_value_nochange(v: P) -> c_int;
    fn sqlite3_value_dup(v: P) -> P;
    fn sqlite3_value_free(v: P);
    fn sqlite3_result_text(c: P, p: *const u8, n: c_int, d: isize);
    fn sqlite3_result_text64(c: P, p: *const u8, n: u64, d: isize, enc: u8);
    fn sqlite3_result_blob64(c: P, p: *const u8, n: u64, d: isize);
    fn sqlite3_result_error(c: P, p: *const u8, n: c_int);
    fn sqlite3_result_error_code(c: P, rc: c_int);
    fn sqlite3_result_error_toobig(c: P);
    fn sqlite3_result_error_nomem(c: P);
    fn sqlite3_result_zeroblob(c: P, n: c_int);
    fn sqlite3_result_zeroblob64(c: P, n: u64) -> c_int;
    fn sqlite3_result_subtype(c: P, t: u32);
    fn sqlite3_result_int64(c: P, v: i64);
    fn sqlite3_result_double(c: P, v: f64);
    fn sqlite3_result_null(c: P);
    fn sqlite3_result_value(c: P, v: P);
    fn sqlite3_user_data(c: P) -> P;
    fn sqlite3_aggregate_context(c: P, n: c_int) -> *mut u8;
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
    fn sqlite3_create_collation_v2(
        db: P,
        name: S,
        enc: c_int,
        app: P,
        f: Option<extern "C" fn(P, c_int, *const u8, c_int, *const u8) -> c_int>,
        d: Option<Destroy>,
    ) -> c_int;
    fn sqlite3_overload_function(db: P, name: S, n: c_int) -> c_int;
    fn sqlite3_update_hook(db: P, f: Option<extern "C" fn(P, c_int, S, S, i64)>, a: P) -> P;
    fn sqlite3_commit_hook(db: P, f: Option<extern "C" fn(P) -> c_int>, a: P) -> P;
    fn sqlite3_rollback_hook(db: P, f: Option<extern "C" fn(P)>, a: P) -> P;
    fn sqlite3_wal_hook(db: P, f: Option<extern "C" fn(P, P, S, c_int) -> c_int>, a: P) -> P;
    fn sqlite3_preupdate_hook(
        db: P,
        f: Option<extern "C" fn(P, P, c_int, S, S, i64, i64)>,
        a: P,
    ) -> P;
    fn sqlite3_trace_v2(
        db: P,
        mask: u32,
        f: Option<extern "C" fn(u32, P, P, P) -> c_int>,
        a: P,
    ) -> c_int;
    fn sqlite3_progress_handler(db: P, n: c_int, f: Option<extern "C" fn(P) -> c_int>, a: P);
    fn sqlite3_busy_handler(db: P, f: Option<extern "C" fn(P, c_int) -> c_int>, a: P) -> c_int;
    fn sqlite3_set_authorizer(
        db: P,
        f: Option<extern "C" fn(P, c_int, S, S, S, S) -> c_int>,
        a: P,
    ) -> c_int;
    fn sqlite3_collation_needed(db: P, a: P, f: Option<extern "C" fn(P, P, c_int, S)>) -> c_int;
    fn sqlite3_collation_needed16(
        db: P,
        a: P,
        f: Option<extern "C" fn(P, P, c_int, *const u16)>,
    ) -> c_int;
    fn sqlite3_unlock_notify(db: P, f: Option<extern "C" fn(*mut P, c_int)>, a: P) -> c_int;
    fn sqlite3_wal_checkpoint_v2(
        db: P,
        name: S,
        mode: c_int,
        log: *mut c_int,
        done: *mut c_int,
    ) -> c_int;
    fn sqlite3_strglob(p: S, s: S) -> c_int;
    fn sqlite3_strlike(p: S, s: S, e: u32) -> c_int;
    fn sqlite3_stricmp(a: S, b: S) -> c_int;
    fn sqlite3_strnicmp(a: S, b: S, n: c_int) -> c_int;
    fn sqlite3_complete(s: S) -> c_int;
    fn sqlite3_complete16(s: *const u16) -> c_int;
    fn sqlite3_incomplete(s: S) -> i64;
    fn sqlite3_keyword_check(s: S, n: c_int) -> c_int;
    fn sqlite3_compileoption_used(s: S) -> c_int;
    fn sqlite3_str_new(db: P) -> P;
    fn sqlite3_str_append(s: P, z: *const u8, n: c_int);
    fn sqlite3_str_appendall(s: P, z: S);
    fn sqlite3_str_appendchar(s: P, n: c_int, c: c_char);
    fn sqlite3_str_truncate(s: P, n: c_int);
    fn sqlite3_str_length(s: P) -> c_int;
    fn sqlite3_str_errcode(s: P) -> c_int;
    fn sqlite3_str_value(s: P) -> S;
    fn sqlite3_str_reset(s: P);
    fn sqlite3_str_finish(s: P) -> *mut c_char;
    fn sqlite3_malloc(n: c_int) -> P;
    fn sqlite3_malloc64(n: u64) -> P;
    fn sqlite3_realloc(p: P, n: c_int) -> P;
    fn sqlite3_realloc64(p: P, n: u64) -> P;
    fn sqlite3_msize(p: P) -> u64;
    fn sqlite3_free(p: P);
    fn sqlite3_get_table(
        db: P,
        sql: S,
        out: *mut *mut *mut c_char,
        rows: *mut c_int,
        cols: *mut c_int,
        err: *mut *mut c_char,
    ) -> c_int;
    fn sqlite3_free_table(t: *mut *mut c_char);
    fn sqlite3_table_column_metadata(
        db: P,
        z: S,
        t: S,
        c: S,
        decl: *mut S,
        coll: *mut S,
        nn: *mut c_int,
        pk: *mut c_int,
        ai: *mut c_int,
    ) -> c_int;
    fn sqlite3_blob_open(db: P, z: S, t: S, c: S, row: i64, write: c_int, out: *mut P) -> c_int;
    fn sqlite3_blob_read(b: P, to: *mut u8, n: c_int, at: c_int) -> c_int;
    fn sqlite3_blob_reopen(b: P, row: i64) -> c_int;
    fn sqlite3_blob_bytes(b: P) -> c_int;
    fn sqlite3_blob_close(b: P) -> c_int;
    fn sqlite3_create_filename(d: S, j: S, w: S, n: c_int, params: *const S) -> S;
    fn sqlite3_free_filename(f: S);
    fn sqlite3_uri_parameter(f: S, p: S) -> S;
    fn sqlite3_uri_boolean(f: S, p: S, d: c_int) -> c_int;
    fn sqlite3_uri_int64(f: S, p: S, d: i64) -> i64;
    fn sqlite3_uri_key(f: S, n: c_int) -> S;
    fn sqlite3_bind_pointer(st: P, i: c_int, p: P, t: S, d: Option<Destroy>) -> c_int;
}

/// SQLITE_TRANSIENT: ox-sqlite copies what it is given, too.
const COPY: isize = -1;

/// The C string for these bytes: up to the first NUL.
fn cs(b: &[u8]) -> CString {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    CString::new(&b[..n]).unwrap()
}
unsafe fn text(p: S) -> String {
    if p.is_null() {
        "none".into()
    } else {
        esc(CStr::from_ptr(p).to_bytes())
    }
}
unsafe fn units(p: *const u16) -> Vec<u16> {
    let mut v = Vec::new();
    while *p.add(v.len()) != 0 {
        v.push(*p.add(v.len()));
    }
    v
}
unsafe fn text16(p: *const u16) -> String {
    if p.is_null() {
        "none".into()
    } else {
        esc16(&units(p))
    }
}
unsafe fn bytes(p: *const u8, n: c_int) -> String {
    if p.is_null() {
        "none".into()
    } else {
        esc(std::slice::from_raw_parts(p, n as usize))
    }
}
/// The parameter as a C program passes it: NULL and 0, or the data.
fn data(b: &Option<&[u8]>) -> (*const u8, usize) {
    match b {
        Some(b) => (b.as_ptr(), b.len()),
        None => (ptr::null(), 0),
    }
}
fn p(h: H) -> P {
    match h {
        H::C(v) => v as P,
        _ => panic!("not a handle of the original"),
    }
}
fn h(v: P) -> Option<H> {
    if v.is_null() {
        None
    } else {
        Some(H::C(v as usize))
    }
}

// ---- hooks. The parameter C gives back is a number; what belongs to it is
// freed by this program when the registration is replaced, removed or closed,
// as a C program does. A hook that replaces itself still has its own until it
// returns.

#[derive(Default)]
struct Hooks {
    next: usize,
    /// of a number: the callback
    of: HashMap<usize, Arc<Cb>>,
    /// of a connection and a kind of hook: the number
    now: HashMap<(usize, &'static str), usize>,
}
static HOOKS: Mutex<Option<Hooks>> = Mutex::new(None);
fn with<R>(f: impl FnOnce(&mut Hooks) -> R) -> R {
    f(HOOKS.lock().unwrap().get_or_insert_with(Hooks::default))
}
fn call(app: P, handle: Option<H>, a: &[String]) -> c_int {
    let f = with(|x| x.of.get(&(app as usize)).cloned());
    match f {
        Some(f) => f(&mut Orig, handle, a),
        None => {
            say("called after it was removed", a.join(","));
            0
        }
    }
}
extern "C" fn on_update(a: P, op: c_int, d: S, t: S, row: i64) {
    let v = unsafe { [op.to_string(), text(d), text(t), row.to_string()] };
    call(a, None, &v);
}
extern "C" fn on_commit(a: P) -> c_int {
    call(a, None, &[])
}
extern "C" fn on_rollback(a: P) {
    call(a, None, &[]);
}
extern "C" fn on_wal(a: P, db: P, d: S, n: c_int) -> c_int {
    call(a, h(db), &[unsafe { text(d) }, n.to_string()])
}
extern "C" fn on_preupdate(a: P, db: P, op: c_int, d: S, t: S, old: i64, new: i64) {
    let v = unsafe {
        [
            op.to_string(),
            text(d),
            text(t),
            old.to_string(),
            new.to_string(),
        ]
    };
    call(a, h(db), &v);
}
extern "C" fn on_trace(kind: u32, a: P, about: P, x: P) -> c_int {
    let what = if kind == 1 {
        unsafe { text(x as S) }
    } else {
        String::new()
    };
    call(a, h(about), &[kind.to_string(), what])
}
extern "C" fn on_busy(a: P, n: c_int) -> c_int {
    call(a, None, &[n.to_string()])
}
extern "C" fn on_authorizer(a: P, op: c_int, x: S, y: S, d: S, t: S) -> c_int {
    let v = unsafe { [op.to_string(), text(x), text(y), text(d), text(t)] };
    call(a, None, &v)
}
extern "C" fn on_collation(a: P, db: P, enc: c_int, name: S) {
    call(a, h(db), &[enc.to_string(), unsafe { text(name) }]);
}
extern "C" fn on_collation16(a: P, db: P, enc: c_int, name: *const u16) {
    call(a, h(db), &[enc.to_string(), unsafe { text16(name) }]);
}
extern "C" fn on_unlock(a: *mut P, n: c_int) {
    for i in 0..n as usize {
        call(unsafe { *a.add(i) }, None, &[]);
    }
}
extern "C" fn on_exec(a: P, n: c_int, v: *mut *mut c_char, names: *mut *mut c_char) -> c_int {
    let row: Vec<String> = (0..n as usize)
        .map(|i| unsafe {
            let value = if v.is_null() { ptr::null() } else { *v.add(i) };
            format!("{}={}", text(*names.add(i)), text(value))
        })
        .collect();
    let f = unsafe { &*a.cast::<Cb>() };
    f(&mut Orig, None, &row)
}

// ---- functions and collations: C frees what belongs to them

type Trio = Arc<(Option<Fx>, Option<Fx>, Option<Fin>)>;
extern "C" fn drop_trio(a: P) {
    drop(unsafe { Box::from_raw(a.cast::<Trio>()) });
}
unsafe fn trio(c: P) -> Trio {
    (*sqlite3_user_data(c).cast::<Trio>()).clone()
}
unsafe fn values(n: c_int, v: *mut P) -> Vec<H> {
    (0..n as usize).map(|i| H::C(*v.add(i) as usize)).collect()
}
extern "C" fn x_func(c: P, n: c_int, v: *mut P) {
    let (t, v) = unsafe { (trio(c), values(n, v)) };
    t.0.as_ref().unwrap()(&mut Orig, H::C(c as usize), &v);
}
extern "C" fn x_step(c: P, n: c_int, v: *mut P) {
    let (t, v) = unsafe { (trio(c), values(n, v)) };
    t.1.as_ref().unwrap()(&mut Orig, H::C(c as usize), &v);
}
extern "C" fn x_final(c: P) {
    let t = unsafe { trio(c) };
    t.2.as_ref().unwrap()(&mut Orig, H::C(c as usize));
}
extern "C" fn drop_cmp(a: P) {
    drop(unsafe { Box::from_raw(a.cast::<Arc<Cmp>>()) });
}
extern "C" fn x_compare(a: P, n: c_int, x: *const u8, m: c_int, y: *const u8) -> c_int {
    unsafe {
        let f = (*a.cast::<Arc<Cmp>>()).clone();
        let of = |p: *const u8, n: c_int| {
            if p.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(p, n as usize)
            }
        };
        f(&mut Orig, of(x, n), of(y, m))
    }
}

// ---- fts5 (fts5.h)

#[repr(C)]
struct Fts5Api {
    version: c_int,
    create_tokenizer: P,
    find_tokenizer: P,
    create_function: extern "C" fn(*mut Fts5Api, S, P, Aux, Option<Destroy>) -> c_int,
}
type Aux = extern "C" fn(*const Ext, P, P, c_int, *mut P);
type OnToken = extern "C" fn(P, c_int, S, c_int, c_int, c_int) -> c_int;
type OnPhrase = extern "C" fn(*const Ext, P, P) -> c_int;
#[repr(C)]
struct Ext {
    version: c_int,
    user_data: P,
    column_count: extern "C" fn(P) -> c_int,
    row_count: extern "C" fn(P, *mut i64) -> c_int,
    column_total_size: extern "C" fn(P, c_int, *mut i64) -> c_int,
    tokenize: extern "C" fn(P, *const u8, c_int, P, OnToken) -> c_int,
    phrase_count: extern "C" fn(P) -> c_int,
    phrase_size: extern "C" fn(P, c_int) -> c_int,
    inst_count: extern "C" fn(P, *mut c_int) -> c_int,
    inst: extern "C" fn(P, c_int, *mut c_int, *mut c_int, *mut c_int) -> c_int,
    rowid: extern "C" fn(P) -> i64,
    column_text: P,
    column_size: extern "C" fn(P, c_int, *mut c_int) -> c_int,
    query_phrase: extern "C" fn(P, c_int, P, OnPhrase) -> c_int,
    set_auxdata: extern "C" fn(P, P, Option<Destroy>) -> c_int,
}
/// What the callbacks inside count: rows or tokens, when to stop, with what.
struct Count(i32, i32, i32);
impl Count {
    fn one(&mut self) -> c_int {
        self.0 += 1;
        if self.0 == self.1 {
            self.2
        } else {
            0
        }
    }
}
extern "C" fn on_token(a: P, flags: c_int, t: S, n: c_int, from: c_int, to: c_int) -> c_int {
    let t = unsafe { bytes(t.cast(), n) };
    say("token", format!("{flags}:{t}:{from}:{to}"));
    unsafe { (*a.cast::<Count>()).one() }
}
extern "C" fn on_phrase(x: *const Ext, f: P, a: P) -> c_int {
    unsafe {
        say("phrase row", ((*x).rowid)(f));
        (*a.cast::<Count>()).one()
    }
}
extern "C" fn drop_held(a: P) {
    drop(unsafe { Box::from_raw(a.cast::<Held>()) });
}
extern "C" fn probe_aux(x: *const Ext, f: P, c: P, _n: c_int, _v: *mut P) {
    unsafe {
        let x = &*x;
        say("row", (x.rowid)(f));
        say("columns", (x.column_count)(f));
        let mut n = 0i64;
        let rc = (x.row_count)(f, &mut n);
        say("rows", format!("{rc},{n}"));
        for i in [-1, 0, 1, 2, 99] {
            let (mut total, mut size) = (0i64, 0);
            let rc = (x.column_total_size)(f, i, &mut total);
            let rc2 = (x.column_size)(f, i, &mut size);
            say("sizes", format!("{i}:{rc},{total},{rc2},{size}"));
        }
        say("phrases", (x.phrase_count)(f));
        for i in [-1, 0, 1, 9] {
            say("phrase size", (x.phrase_size)(f, i));
        }
        let mut m = 0;
        let rc = (x.inst_count)(f, &mut m);
        say("inst", format!("{rc},{m}"));
        for i in -1..=m {
            let (mut a, mut b, mut d) = (0, 0, 0);
            let rc = (x.inst)(f, i, &mut a, &mut b, &mut d);
            say("inst", format!("{i}:{rc},{a},{b},{d}"));
        }
        for (s, stop, with) in [
            (&b"Two  words, h\xc3\xa9re"[..], 0, 0),
            (b"", 0, 0),
            (b"a b c", 2, 101),
            (b"a b c", 2, 7),
        ] {
            let mut count = Count(0, stop, with);
            let to: *mut Count = &mut count;
            let rc = (x.tokenize)(f, s.as_ptr(), s.len() as c_int, to.cast(), on_token);
            say("tokenize", format!("{rc},{}", count.0));
        }
        for (i, stop, with) in [(0, 0, 0), (0, 1, 101), (0, 1, 1), (-1, 0, 0), (9, 0, 0)] {
            let mut count = Count(0, stop, with);
            let to: *mut Count = &mut count;
            let rc = (x.query_phrase)(f, i, to.cast(), on_phrase);
            say("query phrase", format!("{i}:{rc},{}", count.0));
        }
        for v in [1, 2] {
            let d: P = Box::into_raw(Box::new(Held::new(v))).cast();
            let rc = (x.set_auxdata)(f, d, Some(drop_held));
            say("auxdata", format!("{rc}, live {}", live()));
        }
        sqlite3_result_int64(c, (x.rowid)(f));
    }
}

pub struct Orig;

impl Api for Orig {
    fn open(&mut self, name: &str) -> H {
        let mut db: P = ptr::null_mut();
        let rc = unsafe { sqlite3_open(cs(name.as_bytes()).as_ptr(), &mut db) };
        assert_eq!(rc, 0, "open");
        H::C(db as usize)
    }
    fn close(&mut self, db: H) -> i32 {
        let rc = unsafe { sqlite3_close(p(db)) };
        if rc == 0 {
            let gone: Vec<Arc<Cb>> = with(|x| {
                let here = p(db) as usize;
                let ids: Vec<usize> = x
                    .now
                    .iter()
                    .filter(|(k, _)| k.0 == here)
                    .map(|(_, id)| *id)
                    .collect();
                x.now.retain(|k, _| k.0 != here);
                let v: Vec<Arc<Cb>> = ids.iter().filter_map(|id| x.of.remove(id)).collect();
                v
            });
            drop(gone);
        }
        rc
    }
    fn exec(&mut self, db: H, sql: &[u8], cb: Option<Cb>) -> (i32, String) {
        let mut err: *mut c_char = ptr::null_mut();
        let (f, a): (Option<Xexec>, P) = match &cb {
            Some(cb) => {
                let a: *const Cb = cb;
                (Some(on_exec), a as P)
            }
            None => (None, ptr::null_mut()),
        };
        unsafe {
            let rc = sqlite3_exec(p(db), cs(sql).as_ptr(), f, a, &mut err);
            let s = text(err);
            sqlite3_free(err.cast());
            (rc, s)
        }
    }
    fn prepare(&mut self, db: H, sql: Option<&[u8]>, wide: bool) -> (i32, Option<H>, usize) {
        let mut st: P = ptr::null_mut();
        let (z, n) = data(&sql);
        unsafe {
            let (rc, tail) = if wide {
                let mut tail: P = ptr::null_mut();
                let rc = sqlite3_prepare16_v2(p(db), z as P, n as c_int, &mut st, &mut tail);
                (rc, tail as usize)
            } else {
                let mut tail: S = ptr::null();
                let rc = sqlite3_prepare_v2(p(db), z.cast(), n as c_int, &mut st, &mut tail);
                (rc, tail as usize)
            };
            let left = if rc == 0 && tail != 0 {
                (z as usize + n).wrapping_sub(tail)
            } else {
                0
            };
            (rc, h(st), left)
        }
    }
    fn step(&mut self, st: H) -> i32 {
        unsafe { sqlite3_step(p(st)) }
    }
    fn reset(&mut self, st: H) -> i32 {
        unsafe { sqlite3_reset(p(st)) }
    }
    fn finalize(&mut self, st: H) -> i32 {
        unsafe { sqlite3_finalize(p(st)) }
    }
    fn clear(&mut self, st: H) -> i32 {
        unsafe { sqlite3_clear_bindings(p(st)) }
    }
    fn transfer(&mut self, from: H, to: H) -> i32 {
        unsafe { sqlite3_transfer_bindings(p(from), p(to)) }
    }
    fn explain(&mut self, st: H, mode: i32) -> i32 {
        unsafe { sqlite3_stmt_explain(p(st), mode) }
    }
    fn next_stmt(&mut self, db: H, st: Option<H>) -> Option<H> {
        h(unsafe { sqlite3_next_stmt(p(db), st.map_or(ptr::null_mut(), p)) })
    }
    fn info(&mut self, db: H, what: &str) -> String {
        let d = p(db);
        unsafe {
            match what {
                "errcode" => sqlite3_errcode(d).to_string(),
                "extended" => sqlite3_extended_errcode(d).to_string(),
                "errmsg" => text(sqlite3_errmsg(d)),
                "errmsg16" => text16(sqlite3_errmsg16(d)),
                "offset" => sqlite3_error_offset(d).to_string(),
                "changes" => sqlite3_changes(d).to_string(),
                "total" => sqlite3_total_changes(d).to_string(),
                "rowid" => sqlite3_last_insert_rowid(d).to_string(),
                "autocommit" => sqlite3_get_autocommit(d).to_string(),
                "interrupted" => sqlite3_is_interrupted(d).to_string(),
                _ => panic!("{what}"),
            }
        }
    }
    fn set_errmsg(&mut self, db: H, code: i32, msg: &[u8]) -> i32 {
        unsafe { sqlite3_set_errmsg(p(db), code, cs(msg).as_ptr()) }
    }
    fn interrupt(&mut self, db: H) {
        unsafe { sqlite3_interrupt(p(db)) }
    }
    fn schema(&mut self, db: H, what: &str, name: Option<&str>) -> i32 {
        let n = name.map(|n| cs(n.as_bytes()));
        let z = n.as_ref().map_or(ptr::null(), |n| n.as_ptr());
        unsafe {
            match what {
                "txn" => sqlite3_txn_state(p(db), z),
                _ => sqlite3_db_readonly(p(db), z),
            }
        }
    }
    fn db_name(&mut self, db: H, n: i32) -> String {
        unsafe { text(sqlite3_db_name(p(db), n)) }
    }
    fn limit(&mut self, db: H, id: i32, v: i32) -> i32 {
        unsafe { sqlite3_limit(p(db), id, v) }
    }
    fn statement(&mut self, st: H, what: &str) -> String {
        let s = p(st);
        unsafe {
            match what {
                "sql" => text(sqlite3_sql(s)),
                "expanded" => {
                    let z = sqlite3_expanded_sql(s);
                    let r = text(z);
                    sqlite3_free(z.cast());
                    r
                }
                "normalized" => text(sqlite3_normalized_sql(s)),
                "readonly" => sqlite3_stmt_readonly(s).to_string(),
                "busy" => sqlite3_stmt_busy(s).to_string(),
                "isexplain" => sqlite3_stmt_isexplain(s).to_string(),
                "parameters" => sqlite3_bind_parameter_count(s).to_string(),
                "columns" => sqlite3_column_count(s).to_string(),
                "data" => sqlite3_data_count(s).to_string(),
                _ => panic!("{what}"),
            }
        }
    }
    fn parameter_name(&mut self, st: H, i: i32) -> String {
        unsafe { text(sqlite3_bind_parameter_name(p(st), i)) }
    }
    fn parameter_index(&mut self, st: H, name: &[u8]) -> i32 {
        unsafe { sqlite3_bind_parameter_index(p(st), cs(name).as_ptr()) }
    }
    fn column(&mut self, st: H, i: i32, what: &str) -> String {
        let s = p(st);
        unsafe {
            match what {
                "type" => sqlite3_column_type(s, i).to_string(),
                "int" => sqlite3_column_int(s, i).to_string(),
                "int64" => sqlite3_column_int64(s, i).to_string(),
                "double" => format!("{:?}", sqlite3_column_double(s, i)),
                "text" => text(sqlite3_column_text(s, i)),
                "text16" => text16(sqlite3_column_text16(s, i)),
                "bytes" => sqlite3_column_bytes(s, i).to_string(),
                "bytes16" => sqlite3_column_bytes16(s, i).to_string(),
                "blob" => {
                    let b = sqlite3_column_blob(s, i);
                    let n = sqlite3_column_bytes(s, i);
                    bytes(b, n)
                }
                "name" => text(sqlite3_column_name(s, i)),
                "decltype" => text(sqlite3_column_decltype(s, i)),
                "database" => text(sqlite3_column_database_name(s, i)),
                "table" => text(sqlite3_column_table_name(s, i)),
                "origin" => text(sqlite3_column_origin_name(s, i)),
                _ => panic!("{what}"),
            }
        }
    }
    fn value(&mut self, v: H, what: &str) -> String {
        let v = p(v);
        unsafe {
            match what {
                "type" => sqlite3_value_type(v).to_string(),
                "numeric" => sqlite3_value_numeric_type(v).to_string(),
                "int" => sqlite3_value_int(v).to_string(),
                "int64" => sqlite3_value_int64(v).to_string(),
                "double" => format!("{:?}", sqlite3_value_double(v)),
                "text" => text(sqlite3_value_text(v)),
                "text16" => text16(sqlite3_value_text16(v)),
                "bytes" => sqlite3_value_bytes(v).to_string(),
                "bytes16" => sqlite3_value_bytes16(v).to_string(),
                "blob" => {
                    let b = sqlite3_value_blob(v);
                    let n = sqlite3_value_bytes(v);
                    bytes(b, n)
                }
                "encoding" => sqlite3_value_encoding(v).to_string(),
                "subtype" => sqlite3_value_subtype(v).to_string(),
                "frombind" => sqlite3_value_frombind(v).to_string(),
                "nochange" => sqlite3_value_nochange(v).to_string(),
                _ => panic!("{what}"),
            }
        }
    }
    fn value_dup(&mut self, v: H) -> Option<H> {
        h(unsafe { sqlite3_value_dup(p(v)) })
    }
    fn value_free(&mut self, v: H) {
        unsafe { sqlite3_value_free(p(v)) }
    }
    fn bind(&mut self, st: H, i: i32, v: Bind) -> i32 {
        let s = p(st);
        unsafe {
            match v {
                Bind::Text(b) => {
                    let (z, n) = data(&b);
                    sqlite3_bind_text(s, i, z, n as c_int, COPY)
                }
                Bind::Text16(b) => {
                    let (z, n) = data(&b);
                    sqlite3_bind_text16(s, i, z, n as c_int, COPY)
                }
                Bind::Text64(b, enc) => {
                    let (z, n) = data(&b);
                    sqlite3_bind_text64(s, i, z, n as u64, COPY, enc)
                }
                Bind::Blob(b) => {
                    let (z, n) = data(&b);
                    sqlite3_bind_blob(s, i, z, n as c_int, COPY)
                }
                Bind::Blob64(b) => {
                    let (z, n) = data(&b);
                    sqlite3_bind_blob64(s, i, z, n as u64, COPY)
                }
                Bind::Zero(n) => sqlite3_bind_zeroblob(s, i, n),
                Bind::Zero64(n) => sqlite3_bind_zeroblob64(s, i, n),
                Bind::Int(v) => sqlite3_bind_int64(s, i, v),
                Bind::Real(v) => sqlite3_bind_double(s, i, v),
                Bind::Null => sqlite3_bind_null(s, i),
                Bind::Value(v) => sqlite3_bind_value(s, i, p(v)),
                Bind::Carray(b, n, t) => sqlite3_carray_bind(s, i, b.as_ptr(), n, t, COPY),
            }
        }
    }
    fn result(&mut self, c: H, v: Res) -> i32 {
        let c = p(c);
        unsafe {
            match v {
                Res::Text(b) => {
                    let (z, n) = data(&b);
                    sqlite3_result_text(c, z, n as c_int, COPY)
                }
                Res::Text64(b, enc) => {
                    let (z, n) = data(&b);
                    sqlite3_result_text64(c, z, n as u64, COPY, enc)
                }
                Res::Blob64(b) => {
                    let (z, n) = data(&b);
                    sqlite3_result_blob64(c, z, n as u64, COPY)
                }
                Res::Error(b) => {
                    let (z, n) = data(&b);
                    sqlite3_result_error(c, z, n as c_int)
                }
                Res::Code(rc) => sqlite3_result_error_code(c, rc),
                Res::TooBig => sqlite3_result_error_toobig(c),
                Res::NoMem => sqlite3_result_error_nomem(c),
                Res::Zero(n) => sqlite3_result_zeroblob(c, n),
                Res::Zero64(n) => return sqlite3_result_zeroblob64(c, n),
                Res::Subtype(t) => sqlite3_result_subtype(c, t),
                Res::Int(v) => sqlite3_result_int64(c, v),
                Res::Real(v) => sqlite3_result_double(c, v),
                Res::Null => sqlite3_result_null(c),
                Res::Value(v) => sqlite3_result_value(c, p(v)),
            }
        }
        0
    }
    fn add(&mut self, c: H, by: i64) -> Option<i64> {
        unsafe {
            let sum = sqlite3_aggregate_context(p(c), 8).cast::<i64>();
            if sum.is_null() {
                return None;
            }
            *sum += by;
            Some(*sum)
        }
    }
    fn function(
        &mut self,
        db: H,
        name: &[u8],
        n: i32,
        enc: i32,
        f: Option<Fx>,
        s: Option<Fx>,
        e: Option<Fin>,
    ) -> i32 {
        let xf: Option<Xfunc> = if f.is_some() { Some(x_func) } else { None };
        let xs: Option<Xfunc> = if s.is_some() { Some(x_step) } else { None };
        let xe: Option<Xfinal> = if e.is_some() { Some(x_final) } else { None };
        let none = xf.is_none() && xs.is_none() && xe.is_none();
        let (app, d): (P, Option<Destroy>) = if none {
            (ptr::null_mut(), None)
        } else {
            let t: Trio = Arc::new((f, s, e));
            (Box::into_raw(Box::new(t)).cast(), Some(drop_trio))
        };
        unsafe { sqlite3_create_function_v2(p(db), cs(name).as_ptr(), n, enc, app, xf, xs, xe, d) }
    }
    fn collation(&mut self, db: H, name: &[u8], enc: u8, f: Option<Cmp>) -> i32 {
        unsafe {
            match f {
                None => sqlite3_create_collation_v2(
                    p(db),
                    cs(name).as_ptr(),
                    enc as c_int,
                    ptr::null_mut(),
                    None,
                    None,
                ),
                Some(f) => {
                    let a: P = Box::into_raw(Box::new(Arc::new(f))).cast();
                    let rc = sqlite3_create_collation_v2(
                        p(db),
                        cs(name).as_ptr(),
                        enc as c_int,
                        a,
                        Some(x_compare),
                        Some(drop_cmp),
                    );
                    // (C does not call the destructor when this fails)
                    if rc != 0 {
                        drop_cmp(a);
                    }
                    rc
                }
            }
        }
    }
    fn overload(&mut self, db: H, name: &[u8], n: i32) -> i32 {
        unsafe { sqlite3_overload_function(p(db), cs(name).as_ptr(), n) }
    }
    fn hook(&mut self, db: H, k: Hook, cb: Option<Cb>) -> i32 {
        let d = p(db);
        let on = cb.is_some();
        let id = cb.map(|cb| {
            with(|x| {
                x.next += 1;
                let id = x.next;
                x.of.insert(id, Arc::new(cb));
                id
            })
        });
        let a = id.unwrap_or(0) as P;
        let mut rc = 0;
        unsafe {
            match k {
                Hook::Update => {
                    sqlite3_update_hook(d, if on { Some(on_update) } else { None }, a);
                }
                Hook::Commit => {
                    sqlite3_commit_hook(d, if on { Some(on_commit) } else { None }, a);
                }
                Hook::Rollback => {
                    sqlite3_rollback_hook(d, if on { Some(on_rollback) } else { None }, a);
                }
                Hook::Wal => {
                    sqlite3_wal_hook(d, if on { Some(on_wal) } else { None }, a);
                }
                Hook::Preupdate => {
                    sqlite3_preupdate_hook(d, if on { Some(on_preupdate) } else { None }, a);
                }
                Hook::Trace(mask) => {
                    rc = sqlite3_trace_v2(d, mask, if on { Some(on_trace) } else { None }, a);
                }
                Hook::Progress(n) => {
                    sqlite3_progress_handler(d, n, if on { Some(on_commit) } else { None }, a);
                }
                Hook::Busy => {
                    rc = sqlite3_busy_handler(d, if on { Some(on_busy) } else { None }, a);
                }
                Hook::Authorizer => {
                    rc = sqlite3_set_authorizer(d, if on { Some(on_authorizer) } else { None }, a);
                }
                Hook::Collation => {
                    rc = sqlite3_collation_needed(d, a, if on { Some(on_collation) } else { None });
                }
                Hook::Collation16 => {
                    rc = sqlite3_collation_needed16(
                        d,
                        a,
                        if on { Some(on_collation16) } else { None },
                    );
                }
                Hook::Unlock => {
                    rc = sqlite3_unlock_notify(d, if on { Some(on_unlock) } else { None }, a);
                }
            }
        }
        let key = (d as usize, k.name());
        let gone = with(|x| {
            let old = if rc != 0 {
                id
            } else {
                match id {
                    Some(id) => x.now.insert(key, id),
                    None => x.now.remove(&key),
                }
            };
            old.and_then(|o| x.of.remove(&o))
        });
        drop(gone);
        rc
    }
    fn checkpoint(&mut self, db: H, name: Option<&str>, mode: i32) -> String {
        let n = name.map(|n| cs(n.as_bytes()));
        let z = n.as_ref().map_or(ptr::null(), |n| n.as_ptr());
        let (mut a, mut b) = (0, 0);
        let rc = unsafe { sqlite3_wal_checkpoint_v2(p(db), z, mode, &mut a, &mut b) };
        if rc == 0 {
            format!("0,{a},{b}")
        } else {
            rc.to_string()
        }
    }
    fn pure(&mut self, what: &str, a: &[u8], b: &[u8], n: i64) -> i64 {
        let (x, y) = (cs(a), cs(b));
        let r = unsafe {
            match what {
                "strglob" => sqlite3_strglob(x.as_ptr(), y.as_ptr()),
                "strlike" => sqlite3_strlike(x.as_ptr(), y.as_ptr(), n as u32),
                "stricmp" => sqlite3_stricmp(x.as_ptr(), y.as_ptr()),
                "strnicmp" => sqlite3_strnicmp(x.as_ptr(), y.as_ptr(), n as c_int),
                "complete" => sqlite3_complete(x.as_ptr()),
                "complete16" => {
                    let mut u: Vec<u16> = a
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect();
                    u.push(0);
                    sqlite3_complete16(u.as_ptr())
                }
                "incomplete" => return sqlite3_incomplete(x.as_ptr()),
                "keyword" => sqlite3_keyword_check(x.as_ptr(), n as c_int),
                "option" => sqlite3_compileoption_used(x.as_ptr()),
                _ => panic!("{what}"),
            }
        };
        r as i64
    }
    fn errstr(&mut self, rc: i32) -> String {
        unsafe { text(sqlite3_errstr(rc)) }
    }
    fn str_new(&mut self, db: Option<H>) -> Option<H> {
        h(unsafe { sqlite3_str_new(db.map_or(ptr::null_mut(), p)) })
    }
    fn str_do(&mut self, s: H, what: &str, b: &[u8], n: i32) -> String {
        let s = p(s);
        unsafe {
            match what {
                "append" => sqlite3_str_append(s, b.as_ptr(), b.len() as c_int),
                "appendall" => sqlite3_str_appendall(s, cs(b).as_ptr()),
                "char" => sqlite3_str_appendchar(s, n, b[0] as c_char),
                "truncate" => sqlite3_str_truncate(s, n),
                "reset" => sqlite3_str_reset(s),
                "finish" => {
                    let z = sqlite3_str_finish(s);
                    let r = text(z);
                    sqlite3_free(z.cast());
                    return r;
                }
                _ => panic!("{what}"),
            }
            format!(
                "{},{},{}",
                sqlite3_str_length(s),
                sqlite3_str_errcode(s),
                text(sqlite3_str_value(s))
            )
        }
    }
    fn memory(&mut self, what: &str, block: Option<H>, n: i64) -> Option<H> {
        let b = block.map_or(ptr::null_mut(), p);
        h(unsafe {
            match what {
                "malloc" => sqlite3_malloc(n as c_int),
                "malloc64" => sqlite3_malloc64(n as u64),
                "realloc" => sqlite3_realloc(b, n as c_int),
                "realloc64" => sqlite3_realloc64(b, n as u64),
                "free" => {
                    sqlite3_free(b);
                    ptr::null_mut()
                }
                _ => panic!("{what}"),
            }
        })
    }
    fn msize(&mut self, block: H) -> u64 {
        unsafe { sqlite3_msize(p(block)) }
    }
    fn block_set(&mut self, block: H, n: usize, with: u8) {
        unsafe { ptr::write_bytes(p(block).cast::<u8>(), with, n) }
    }
    fn block_is(&mut self, block: H, n: usize, with: u8) -> bool {
        let b = unsafe { std::slice::from_raw_parts(p(block).cast::<u8>(), n) };
        b.iter().all(|&c| c == with)
    }
    fn get_table(&mut self, db: H, sql: &[u8]) -> String {
        let mut out: *mut *mut c_char = ptr::null_mut();
        let mut err: *mut c_char = ptr::null_mut();
        let (mut r, mut c) = (0, 0);
        unsafe {
            let z = cs(sql);
            let rc = sqlite3_get_table(p(db), z.as_ptr(), &mut out, &mut r, &mut c, &mut err);
            if rc != 0 {
                let s = format!("err {rc} {}", text(err));
                sqlite3_free(err.cast());
                return s;
            }
            let n = (r as usize + 1) * c as usize;
            let v: Vec<String> = (0..n).map(|i| text(*out.add(i))).collect();
            sqlite3_free_table(out);
            format!("{r}x{c}[{}]", v.join("|"))
        }
    }
    fn metadata(&mut self, db: H, z: Option<&str>, t: &str, c: Option<&str>) -> String {
        let z = z.map(|s| cs(s.as_bytes()));
        let c = c.map(|s| cs(s.as_bytes()));
        let of = |s: &Option<CString>| s.as_ref().map_or(ptr::null(), |s| s.as_ptr());
        let (mut decl, mut coll): (S, S) = (ptr::null(), ptr::null());
        let (mut a, mut b, mut d) = (0, 0, 0);
        unsafe {
            let rc = sqlite3_table_column_metadata(
                p(db),
                of(&z),
                cs(t.as_bytes()).as_ptr(),
                of(&c),
                &mut decl,
                &mut coll,
                &mut a,
                &mut b,
                &mut d,
            );
            if rc != 0 {
                return format!("err {rc}");
            }
            format!("{},{},{a},{b},{d}", text(decl), text(coll))
        }
    }
    fn blob_open(&mut self, db: H, t: &str, c: &str, row: i64, w: i32) -> Result<H, i32> {
        let mut b: P = ptr::null_mut();
        let (t, c) = (cs(t.as_bytes()), cs(c.as_bytes()));
        let main = c"main".as_ptr();
        match unsafe { sqlite3_blob_open(p(db), main, t.as_ptr(), c.as_ptr(), row, w, &mut b) } {
            0 => Ok(H::C(b as usize)),
            rc => Err(rc),
        }
    }
    fn blob_read(&mut self, b: H, n: usize, at: i32) -> (i32, Vec<u8>) {
        let mut v = vec![0u8; n];
        let rc = unsafe { sqlite3_blob_read(p(b), v.as_mut_ptr(), n as c_int, at) };
        (rc, v)
    }
    fn blob_reopen(&mut self, b: H, row: i64) -> i32 {
        unsafe { sqlite3_blob_reopen(p(b), row) }
    }
    fn blob_bytes(&mut self, b: H) -> i32 {
        unsafe { sqlite3_blob_bytes(p(b)) }
    }
    fn blob_close(&mut self, b: H) -> i32 {
        unsafe { sqlite3_blob_close(p(b)) }
    }
    fn filename(&mut self, params: &[&str], ask: &[&str]) -> String {
        let v: Vec<CString> = params.iter().map(|s| cs(s.as_bytes())).collect();
        let mut z: Vec<S> = v.iter().map(|s| s.as_ptr()).collect();
        z.push(ptr::null());
        let mut out = Vec::new();
        unsafe {
            let f = sqlite3_create_filename(
                c"a.db".as_ptr(),
                c"a.db-journal".as_ptr(),
                c"a.db-wal".as_ptr(),
                params.len() as c_int / 2,
                z.as_ptr(),
            );
            for a in ask {
                let a = cs(a.as_bytes());
                let a = a.as_ptr();
                out.push(format!(
                    "{},{},{},{}",
                    text(sqlite3_uri_parameter(f, a)),
                    sqlite3_uri_boolean(f, a, 0),
                    sqlite3_uri_boolean(f, a, 7),
                    sqlite3_uri_int64(f, a, -5)
                ));
            }
            for n in -1..=params.len() as c_int / 2 {
                out.push(text(sqlite3_uri_key(f, n)));
            }
            sqlite3_free_filename(f);
        }
        out.join(" ")
    }
    fn fts5_probe(&mut self, db: H) -> i32 {
        let mut api: *mut Fts5Api = ptr::null_mut();
        let st = self.prepare(db, Some(b"SELECT fts5(?1)"), false).1.unwrap();
        unsafe {
            let place: *mut *mut Fts5Api = &mut api;
            sqlite3_bind_pointer(p(st), 1, place.cast(), c"fts5_api_ptr".as_ptr(), None);
            self.step(st);
            self.finalize(st);
            let f = (*api).create_function;
            f(api, c"probe".as_ptr(), ptr::null_mut(), probe_aux, None)
        }
    }
}
