use crate::c_ext::*;
use crate::util::*;
use libsqlite3_sys::*;
use std::collections::BTreeMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Mutex;

pub const CASES: &[&str] = &[
    "val_subtype_with_and_without_flag",
    "val_subtype_across_pass_through",
    "val_subtype_agg_and_window",
    "val_dup_and_free_types",
    "val_dup_mutation_isolation",
    "val_frombind_cases",
    "val_numeric_type_cases",
    "val_nochange_vtab",
    "str_basic_lifecycle",
    "str_empty_and_free",
    "str_db_limit_toobig",
    "str_appendchar_edges",
    "str_appendf_and_vappendf",
    "str_printf_sqlite_specific",
    "snprintf_buffer_sizes",
    "vsnprintf_buffer_sizes",
    "mprintf_and_vmprintf",
    "snprintf_float_edges",
    "snprintf_int_edges",
    "str_append_binary_nul",
    "val_subtype_preserve_in_case_and_coalesce",
    "val_subtype_stripped_by_table_and_cast",
    "val_frombind_in_subquery_and_cte",
    "val_dup_after_type_conversion",
    "str_truncate_and_append_cycle",
    "snprintf_char_repeat_and_width",
    "str_appendf_error_sticky",
    "val_subtype_json_integration",
    "str_finish_empty_and_reset",
    "snprintf_edge_verbs",
    "val_subtype_cte_view_union",
    "val_dup_pointer_value",
    "str_vappendf_vmprintf_vsnprintf_floats",
];

extern "C" {
    fn qa_vmprintf(z_format: *const c_char, ...) -> *mut c_char;
    fn qa_vsnprintf(n: c_int, z_buf: *mut c_char, z_format: *const c_char, ...) -> *mut c_char;
    fn qa_str_vappendf(p: *mut sqlite3_str, z_format: *const c_char, ...);
}

unsafe extern "C" fn fn_sub_make(ctx: *mut sqlite3_context, n: c_int, args: *mut *mut sqlite3_value) {
    sqlite3_result_value(ctx, *args);
    let sub = if n > 1 { sqlite3_value_int(*args.offset(1)) as u32 } else { 42 };
    sqlite3_result_subtype(ctx, sub);
}

unsafe extern "C" fn fn_sub_read(ctx: *mut sqlite3_context, _n: c_int, args: *mut *mut sqlite3_value) {
    let sub = sqlite3_value_subtype(*args);
    sqlite3_result_int64(ctx, sub as i64);
}

unsafe extern "C" fn fn_sub_pass(ctx: *mut sqlite3_context, _n: c_int, args: *mut *mut sqlite3_value) {
    let sub = sqlite3_value_subtype(*args);
    sqlite3_result_value(ctx, *args);
    sqlite3_result_subtype(ctx, sub);
}

unsafe extern "C" fn agg_sub_step(ctx: *mut sqlite3_context, _n: c_int, args: *mut *mut sqlite3_value) {
    let p = sqlite3_aggregate_context(ctx, 8).cast::<i64>();
    *p += sqlite3_value_int64(*args);
}
unsafe extern "C" fn agg_sub_final(ctx: *mut sqlite3_context) {
    let p = sqlite3_aggregate_context(ctx, 8).cast::<i64>();
    let v = if p.is_null() { 0 } else { *p };
    sqlite3_result_int64(ctx, v);
    sqlite3_result_subtype(ctx, 77);
}
unsafe extern "C" fn win_sub_val(ctx: *mut sqlite3_context) {
    let p = sqlite3_aggregate_context(ctx, 8).cast::<i64>();
    let v = if p.is_null() { 0 } else { *p };
    sqlite3_result_int64(ctx, v);
    sqlite3_result_subtype(ctx, 88);
}
unsafe extern "C" fn win_sub_inv(ctx: *mut sqlite3_context, _n: c_int, args: *mut *mut sqlite3_value) {
    let p = sqlite3_aggregate_context(ctx, 8).cast::<i64>();
    *p -= sqlite3_value_int64(*args);
}

unsafe extern "C" fn fn_dup_inspect(ctx: *mut sqlite3_context, _n: c_int, args: *mut *mut sqlite3_value) {
    let orig = *args;
    let dup = sqlite3_value_dup(orig);
    if dup.is_null() {
        sqlite3_result_text(ctx, c"dup_null".as_ptr(), -1, SQLITE_TRANSIENT());
        return;
    }
    let ty = sqlite3_value_type(dup);
    let sub = sqlite3_value_subtype(dup);
    let bytes = sqlite3_value_bytes(dup);
    let txt = match ty {
        SQLITE_NULL => "NULL".to_string(),
        SQLITE_INTEGER => sqlite3_value_int64(dup).to_string(),
        SQLITE_FLOAT => format!("{:.3}", sqlite3_value_double(dup)),
        SQLITE_BLOB => {
            let p = sqlite3_value_blob(dup);
            if p.is_null() {
                format!("blob({bytes}):empty")
            } else {
                format!("blob({bytes}):{}", hex(std::slice::from_raw_parts(p.cast::<u8>(), bytes as usize)))
            }
        }
        SQLITE_TEXT => cstr_opt(sqlite3_value_text(dup).cast()).unwrap_or_default(),
        _ => "?".to_string(),
    };
    sqlite3_value_free(dup);
    let s = format!("ty={ty},sub={sub},b={bytes},v={txt}");
    let cs = CString::new(s).unwrap();
    sqlite3_result_text(ctx, cs.as_ptr(), cs.as_bytes().len() as c_int, SQLITE_TRANSIENT());
}

unsafe extern "C" fn fn_dup_isolate(ctx: *mut sqlite3_context, _n: c_int, args: *mut *mut sqlite3_value) {
    let v0 = *args;
    let v1 = *args.offset(1);
    let d0 = sqlite3_value_dup(v0);
    let d1 = sqlite3_value_dup(v1);
    // Convert original v0 (int 123) to text, check d0 is still integer
    let _ = sqlite3_value_text(v0);
    let d0_ty = sqlite3_value_type(d0);
    let d0_i = sqlite3_value_int64(d0);
    // Apply numeric_type to d1 (text "456"), check original v1 is still text
    let d1_nt = sqlite3_value_numeric_type(d1);
    let v1_ty = sqlite3_value_type(v1);
    let d1_ty = sqlite3_value_type(d1);
    sqlite3_value_free(d0);
    sqlite3_value_free(d1);
    let cs = CString::new(format!("{d0_ty}:{d0_i}|{d1_nt}:{d1_ty}:{v1_ty}")).unwrap();
    sqlite3_result_text(ctx, cs.as_ptr(), cs.as_bytes().len() as c_int, SQLITE_TRANSIENT());
}

unsafe extern "C" fn fn_dup_after_conv(ctx: *mut sqlite3_context, _n: c_int, args: *mut *mut sqlite3_value) {
    let v = *args;
    let _ = sqlite3_value_text(v);
    let d = sqlite3_value_dup(v);
    let ty = sqlite3_value_type(d);
    let iv = sqlite3_value_int64(d);
    let tv = cstr_opt(sqlite3_value_text(d).cast()).unwrap_or_default();
    sqlite3_value_free(d);
    let cs = CString::new(format!("{ty}:{iv}:{tv}")).unwrap();
    sqlite3_result_text(ctx, cs.as_ptr(), cs.as_bytes().len() as c_int, SQLITE_TRANSIENT());
}

unsafe extern "C" fn fn_frombind(ctx: *mut sqlite3_context, _n: c_int, args: *mut *mut sqlite3_value) {
    sqlite3_result_int(ctx, sqlite3_value_frombind(*args));
}

unsafe extern "C" fn fn_numtype(ctx: *mut sqlite3_context, _n: c_int, args: *mut *mut sqlite3_value) {
    let v = *args;
    let before = sqlite3_value_type(v);
    let nt = sqlite3_value_numeric_type(v);
    let after = sqlite3_value_type(v);
    let cs = CString::new(format!("{before}->{nt}({after})")).unwrap();
    sqlite3_result_text(ctx, cs.as_ptr(), cs.as_bytes().len() as c_int, SQLITE_TRANSIENT());
}

// Writable VTab for nochange testing
#[repr(C)]
struct NcTable {
    _base: sqlite3_vtab,
    rows: BTreeMap<i64, (i64, i64)>,
    log: Vec<String>,
}
#[repr(C)]
struct NcCursor {
    _base: sqlite3_vtab_cursor,
    keys: Vec<i64>,
    idx: usize,
}
static NC_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

unsafe extern "C" fn nc_create(
    db: *mut sqlite3,
    _aux: *mut c_void,
    _argc: c_int,
    _argv: *const *const c_char,
    pp_vtab: *mut *mut sqlite3_vtab,
    _pz_err: *mut *mut c_char,
) -> c_int {
    let rc = sqlite3_declare_vtab(db, c"CREATE TABLE x(a INT, b INT)".as_ptr());
    if rc != SQLITE_OK {
        return rc;
    }
    let mut rows = BTreeMap::new();
    rows.insert(1, (10, 20));
    rows.insert(2, (30, 40));
    let t = Box::new(NcTable {
        _base: std::mem::zeroed(),
        rows,
        log: Vec::new(),
    });
    *pp_vtab = Box::into_raw(t).cast();
    SQLITE_OK
}
unsafe extern "C" fn nc_destroy(vtab: *mut sqlite3_vtab) -> c_int {
    drop(Box::from_raw(vtab.cast::<NcTable>()));
    SQLITE_OK
}
unsafe extern "C" fn nc_best_index(_vtab: *mut sqlite3_vtab, info: *mut sqlite3_index_info) -> c_int {
    (*info).estimatedCost = 10.0;
    (*info).estimatedRows = 10;
    SQLITE_OK
}
unsafe extern "C" fn nc_open(_vtab: *mut sqlite3_vtab, pp_cur: *mut *mut sqlite3_vtab_cursor) -> c_int {
    let c = Box::new(NcCursor {
        _base: std::mem::zeroed(),
        keys: Vec::new(),
        idx: 0,
    });
    *pp_cur = Box::into_raw(c).cast();
    SQLITE_OK
}
unsafe extern "C" fn nc_close(cur: *mut sqlite3_vtab_cursor) -> c_int {
    drop(Box::from_raw(cur.cast::<NcCursor>()));
    SQLITE_OK
}
unsafe extern "C" fn nc_filter(
    cur: *mut sqlite3_vtab_cursor,
    _idx_num: c_int,
    _idx_str: *const c_char,
    _argc: c_int,
    _argv: *mut *mut sqlite3_value,
) -> c_int {
    let c = &mut *(cur.cast::<NcCursor>());
    let t = &*(c._base.pVtab.cast::<NcTable>());
    c.keys = t.rows.keys().copied().collect();
    c.idx = 0;
    SQLITE_OK
}
unsafe extern "C" fn nc_next(cur: *mut sqlite3_vtab_cursor) -> c_int {
    let c = &mut *(cur.cast::<NcCursor>());
    c.idx += 1;
    SQLITE_OK
}
unsafe extern "C" fn nc_eof(cur: *mut sqlite3_vtab_cursor) -> c_int {
    let c = &*(cur.cast::<NcCursor>());
    (c.idx >= c.keys.len()) as c_int
}
unsafe extern "C" fn nc_column(cur: *mut sqlite3_vtab_cursor, ctx: *mut sqlite3_context, col: c_int) -> c_int {
    let c = &*(cur.cast::<NcCursor>());
    let t = &*(c._base.pVtab.cast::<NcTable>());
    let nc = sqlite3_vtab_nochange(ctx);
    let rid = c.keys[c.idx];
    NC_LOG.lock().unwrap().push(format!("col({rid},{col},nc={nc})"));
    if nc != 0 {
        return SQLITE_OK;
    }
    let (a, b) = t.rows[&rid];
    sqlite3_result_int64(ctx, if col == 0 { a } else { b });
    SQLITE_OK
}
unsafe extern "C" fn nc_rowid(cur: *mut sqlite3_vtab_cursor, p_rowid: *mut i64) -> c_int {
    let c = &*(cur.cast::<NcCursor>());
    *p_rowid = c.keys[c.idx];
    SQLITE_OK
}
unsafe extern "C" fn nc_update(
    vtab: *mut sqlite3_vtab,
    argc: c_int,
    argv: *mut *mut sqlite3_value,
    p_rowid: *mut i64,
) -> c_int {
    let t = &mut *(vtab.cast::<NcTable>());
    if argc > 1 && sqlite3_value_type(*argv) == SQLITE_INTEGER {
        let old_id = sqlite3_value_int64(*argv);
        let new_id = sqlite3_value_int64(*argv.offset(1));
        let nc0 = sqlite3_value_nochange(*argv.offset(2));
        let nc1 = sqlite3_value_nochange(*argv.offset(3));
        NC_LOG.lock().unwrap().push(format!("upd({old_id}->{new_id},nc0={nc0},nc1={nc1})"));
        let cur = t.rows.remove(&old_id).unwrap();
        let a = if nc0 != 0 { cur.0 } else { sqlite3_value_int64(*argv.offset(2)) };
        let b = if nc1 != 0 { cur.1 } else { sqlite3_value_int64(*argv.offset(3)) };
        t.rows.insert(new_id, (a, b));
        *p_rowid = new_id;
    }
    SQLITE_OK
}

pub fn run(case: &str, _dir: &Path) -> Option<String> {
    if !CASES.contains(&case) {
        return None;
    }
    NC_LOG.lock().unwrap().clear();
    unsafe {
        let out = match case {
            "val_subtype_with_and_without_flag" => {
                let db = open_mem();
                sqlite3_create_function(db, c"sub_make_y".as_ptr(), 2, SQLITE_UTF8 | SQLITE_RESULT_SUBTYPE, null_mut(), Some(fn_sub_make), None, None);
                sqlite3_create_function(db, c"sub_make_n".as_ptr(), 2, SQLITE_UTF8, null_mut(), Some(fn_sub_make), None, None);
                sqlite3_create_function(db, c"sub_read_y".as_ptr(), 1, SQLITE_UTF8 | SQLITE_SUBTYPE, null_mut(), Some(fn_sub_read), None, None);
                sqlite3_create_function(db, c"sub_read_n".as_ptr(), 1, SQLITE_UTF8, null_mut(), Some(fn_sub_read), None, None);
                let r = fmt_rows(query_strs(
                    db,
                    "SELECT sub_read_y(sub_make_y('a', 42)), sub_read_y(sub_make_y('a', 4660)), sub_read_y(sub_make_n('a', 42)), sub_read_n(sub_make_y('a', 42))",
                ));
                sqlite3_close(db);
                r
            }
            "val_subtype_across_pass_through" => {
                let db = open_mem();
                sqlite3_create_function(db, c"sub_make".as_ptr(), 2, SQLITE_UTF8 | SQLITE_RESULT_SUBTYPE, null_mut(), Some(fn_sub_make), None, None);
                sqlite3_create_function(db, c"sub_pass".as_ptr(), 1, SQLITE_UTF8 | SQLITE_SUBTYPE | SQLITE_RESULT_SUBTYPE, null_mut(), Some(fn_sub_pass), None, None);
                sqlite3_create_function(db, c"sub_read".as_ptr(), 1, SQLITE_UTF8 | SQLITE_SUBTYPE, null_mut(), Some(fn_sub_read), None, None);
                let r = fmt_rows(query_strs(
                    db,
                    "SELECT sub_read(sub_pass(sub_make('x', 74))), sub_read(sub_pass(json('{\"a\":1}'))), json_array(sub_pass(json('[1,2]')))",
                ));
                sqlite3_close(db);
                r
            }
            "val_subtype_agg_and_window" => {
                let db = open_mem();
                sqlite3_create_function(db, c"sub_read".as_ptr(), 1, SQLITE_UTF8 | SQLITE_SUBTYPE, null_mut(), Some(fn_sub_read), None, None);
                sqlite3_create_function(db, c"agg_sub".as_ptr(), 1, SQLITE_UTF8 | SQLITE_RESULT_SUBTYPE, null_mut(), None, Some(agg_sub_step), Some(agg_sub_final));
                sqlite3_create_window_function(db, c"win_sub".as_ptr(), 1, SQLITE_UTF8 | SQLITE_RESULT_SUBTYPE, null_mut(), Some(agg_sub_step), Some(agg_sub_final), Some(win_sub_val), Some(win_sub_inv), None);
                exec_ok(db, "CREATE TABLE t(x); INSERT INTO t VALUES (1), (2), (3)");
                let r1 = fmt_rows(query_strs(db, "SELECT sub_read(agg_sub(x)) FROM t"));
                let r2 = fmt_rows(query_strs(db, "SELECT sub_read(win_sub(x) OVER (ORDER BY x ROWS BETWEEN 1 PRECEDING AND CURRENT ROW)) FROM t"));
                sqlite3_close(db);
                format!("{r1}||{r2}")
            }
            "val_dup_and_free_types" => {
                let db = open_mem();
                sqlite3_create_function(db, c"dup_i".as_ptr(), 1, SQLITE_UTF8 | SQLITE_SUBTYPE, null_mut(), Some(fn_dup_inspect), None, None);
                sqlite3_create_function(db, c"sub_make".as_ptr(), 2, SQLITE_UTF8 | SQLITE_RESULT_SUBTYPE, null_mut(), Some(fn_sub_make), None, None);
                let r = fmt_rows(query_strs(
                    db,
                    "SELECT dup_i(NULL), dup_i(-42), dup_i(3.25), dup_i('hi'), dup_i(x'00ab'), dup_i(zeroblob(3)), dup_i(sub_make('z', 55))",
                ));
                sqlite3_close(db);
                r
            }
            "val_dup_mutation_isolation" => {
                let db = open_mem();
                sqlite3_create_function(db, c"dup_iso".as_ptr(), 2, SQLITE_UTF8, null_mut(), Some(fn_dup_isolate), None, None);
                let r = fmt_rows(query_strs(db, "SELECT dup_iso(123, '456')"));
                sqlite3_close(db);
                r
            }
            "val_frombind_cases" => {
                let db = open_mem();
                sqlite3_create_function(db, c"fb".as_ptr(), 1, SQLITE_UTF8, null_mut(), Some(fn_frombind), None, None);
                exec_ok(db, "CREATE TABLE t(x TEXT)");
                let mut ins = null_mut();
                sqlite3_prepare_v2(db, c"INSERT INTO t VALUES (?1)".as_ptr(), -1, &mut ins, null_mut());
                sqlite3_bind_text(ins, 1, c"row".as_ptr(), -1, SQLITE_TRANSIENT());
                sqlite3_step(ins);
                sqlite3_finalize(ins);
                let mut st = null_mut();
                sqlite3_prepare_v2(db, c"SELECT fb(?1), fb(:nm), fb('lit'), fb(123), fb(?1 || ''), fb(CAST(?1 AS TEXT)), fb(coalesce(?1, 'x')), fb((SELECT x FROM t)) FROM t".as_ptr(), -1, &mut st, null_mut());
                sqlite3_bind_text(st, 1, c"p1".as_ptr(), -1, SQLITE_TRANSIENT());
                sqlite3_bind_int(st, 2, 7);
                sqlite3_step(st);
                let mut vals = Vec::new();
                for i in 0..8 {
                    vals.push(sqlite3_column_int(st, i).to_string());
                }
                sqlite3_finalize(st);
                sqlite3_close(db);
                vals.join(",")
            }
            "val_numeric_type_cases" => {
                let db = open_mem();
                sqlite3_create_function(db, c"nt".as_ptr(), 1, SQLITE_UTF8, null_mut(), Some(fn_numtype), None, None);
                let r = fmt_rows(query_strs(
                    db,
                    "SELECT nt('123'), nt(' -45 '), nt('3.14'), nt('1e5'), nt('123abc'), nt(''), nt('007'), nt('9223372036854775807'), nt('9223372036854775808'), nt(x'313233'), nt(5), nt(2.5), nt(NULL)",
                ));
                sqlite3_close(db);
                r
            }
            "val_nochange_vtab" => {
                let db = open_mem();
                let mut m: sqlite3_module = std::mem::zeroed();
                m.iVersion = 1;
                m.xCreate = Some(nc_create);
                m.xConnect = Some(nc_create);
                m.xBestIndex = Some(nc_best_index);
                m.xDisconnect = Some(nc_destroy);
                m.xDestroy = Some(nc_destroy);
                m.xOpen = Some(nc_open);
                m.xClose = Some(nc_close);
                m.xFilter = Some(nc_filter);
                m.xNext = Some(nc_next);
                m.xEof = Some(nc_eof);
                m.xColumn = Some(nc_column);
                m.xRowid = Some(nc_rowid);
                m.xUpdate = Some(nc_update);
                sqlite3_create_module_v2(db, c"nc_mod".as_ptr(), &m, null_mut(), None);
                exec_ok(db, "CREATE VIRTUAL TABLE vt USING nc_mod");
                exec_ok(db, "UPDATE vt SET b = 99 WHERE rowid = 1");
                let r = fmt_rows(query_strs(db, "SELECT rowid, a, b FROM vt ORDER BY rowid"));
                sqlite3_close(db);
                format!("{r}|log={}", NC_LOG.lock().unwrap().join(";"))
            }
            "str_basic_lifecycle" => {
                let s = sqlite3_str_new(null_mut());
                sqlite3_str_append(s, c"hello".as_ptr(), 5);
                sqlite3_str_appendchar(s, 2, b'!' as c_char);
                sqlite3_str_appendall(s, c" world".as_ptr());
                let l1 = sqlite3_str_length(s);
                let v1 = cstr_opt(sqlite3_str_value(s)).unwrap_or_default();
                sqlite3_str_truncate(s, 7);
                let l2 = sqlite3_str_length(s);
                sqlite3_str_truncate(s, 100);
                let l3 = sqlite3_str_length(s);
                sqlite3_str_truncate(s, -5);
                let l4 = sqlite3_str_length(s);
                sqlite3_str_reset(s);
                let l5 = sqlite3_str_length(s);
                sqlite3_str_appendall(s, c"final".as_ptr());
                let ec = sqlite3_str_errcode(s);
                let fin = sqlite3_str_finish(s);
                let fin_s = cstr_opt(fin).unwrap_or("None".into());
                if !fin.is_null() {
                    sqlite3_free(fin.cast());
                }
                format!("{l1}:{v1}|{l2}:{l3}:{l4}:{l5}|ec={ec}|fin={fin_s}")
            }
            "str_empty_and_free" => {
                let s1 = sqlite3_str_new(null_mut());
                let l1 = sqlite3_str_length(s1);
                let v1 = cstr_opt(sqlite3_str_value(s1)).unwrap_or("None".into());
                let ec1 = sqlite3_str_errcode(s1);
                let fin1 = sqlite3_str_finish(s1);
                let f1 = cstr_opt(fin1).unwrap_or("None".into());
                if !fin1.is_null() {
                    sqlite3_free(fin1.cast());
                }
                let s2 = sqlite3_str_new(null_mut());
                sqlite3_str_appendall(s2, c"discard".as_ptr());
                sqlite3_str_free(s2);
                format!("{l1}:{v1}:{ec1}:{f1}")
            }
            "str_db_limit_toobig" => {
                let db = open_mem();
                sqlite3_limit(db, SQLITE_LIMIT_LENGTH, 20);
                let eff = sqlite3_limit(db, SQLITE_LIMIT_LENGTH, -1);
                let s = sqlite3_str_new(db);
                sqlite3_str_appendall(s, c"0123456789".as_ptr());
                let ec1 = sqlite3_str_errcode(s);
                let big = CString::new(vec![b'x'; eff as usize + 5]).unwrap();
                sqlite3_str_appendall(s, big.as_ptr());
                let ec2 = sqlite3_str_errcode(s);
                let l2 = sqlite3_str_length(s);
                let v2 = cstr_opt(sqlite3_str_value(s)).unwrap_or("None".into());
                let fin = sqlite3_str_finish(s);
                let f = cstr_opt(fin).unwrap_or("None".into());
                if !fin.is_null() {
                    sqlite3_free(fin.cast());
                }
                sqlite3_close(db);
                format!("{ec1},{ec2},{l2},{v2},{f}")
            }
            "str_appendchar_edges" => {
                let s = sqlite3_str_new(null_mut());
                sqlite3_str_appendchar(s, 0, b'x' as c_char);
                sqlite3_str_appendchar(s, -5, b'x' as c_char);
                sqlite3_str_appendchar(s, 4, b'A' as c_char);
                sqlite3_str_appendchar(s, 2, 0);
                sqlite3_str_appendchar(s, 2, b'B' as c_char);
                let len = sqlite3_str_length(s);
                let val = cstr_opt(sqlite3_str_value(s)).unwrap_or("None".into());
                let fin = sqlite3_str_finish(s);
                let f = cstr_opt(fin).unwrap_or("None".into());
                if !fin.is_null() {
                    sqlite3_free(fin.cast());
                }
                format!("{len}:{val}:{f}")
            }
            "str_appendf_and_vappendf" => {
                let s = sqlite3_str_new(null_mut());
                sqlite3_str_appendf(
                    s,
                    c"%d|%i|%u|%o|%x|%X|%lld|%llu|%c|%.3s|%*.*s|%-5d|%05d|%+d|% d|%#x|%#o|%%".as_ptr(),
                    -7 as c_int,
                    42 as c_int,
                    42u32,
                    9u32,
                    255u32,
                    255u32,
                    -(1i64 << 40),
                    (1u64 << 50),
                    b'Z' as c_int,
                    c"abcdef".as_ptr(),
                    5 as c_int,
                    2 as c_int,
                    c"wxyz".as_ptr(),
                    3 as c_int,
                    -3 as c_int,
                    3 as c_int,
                    3 as c_int,
                    255u32,
                    8u32,
                );
                qa_str_vappendf(s, c"|v=%p:%.2f".as_ptr(), null::<c_void>(), 2.5f64);
                let fin = sqlite3_str_finish(s);
                let out_s = cstr_opt(fin).unwrap_or("None".into());
                if !fin.is_null() {
                    sqlite3_free(fin.cast());
                }
                out_s
            }
            "str_printf_sqlite_specific" => {
                let s = sqlite3_str_new(null_mut());
                sqlite3_str_appendf(
                    s,
                    c"%q|%q|%Q|%Q|%w|%w|%!f|%!g|%.*Q|%.*q|%.*w".as_ptr(),
                    null::<c_char>(),
                    c"it's".as_ptr(),
                    null::<c_char>(),
                    c"a'b".as_ptr(),
                    null::<c_char>(),
                    c"a\"b".as_ptr(),
                    3.0f64,
                    3.0f64,
                    3 as c_int,
                    c"ab'cd".as_ptr(),
                    3 as c_int,
                    c"ab'cd".as_ptr(),
                    3 as c_int,
                    c"ab\"cd".as_ptr(),
                );
                let fin = sqlite3_str_finish(s);
                let out_s = cstr_opt(fin).unwrap_or("None".into());
                if !fin.is_null() {
                    sqlite3_free(fin.cast());
                }
                out_s
            }
            "snprintf_buffer_sizes" => {
                let mut res = Vec::new();
                for sz in [0usize, 1, 2, 5, 16] {
                    let mut buf = vec![0xAAu8; sz.max(1)];
                    if sz == 0 {
                        sqlite3_snprintf(0, null_mut(), c"hello-%d".as_ptr(), 42 as c_int);
                        res.push("0:ok".to_string());
                    } else {
                        sqlite3_snprintf(sz as c_int, buf.as_mut_ptr().cast(), c"hello-%d".as_ptr(), 42 as c_int);
                        res.push(format!("{sz}:{}", hex(&buf)));
                    }
                }
                res.join(";")
            }
            "vsnprintf_buffer_sizes" => {
                let mut res = Vec::new();
                for sz in [0usize, 1, 4, 12] {
                    let mut buf = vec![0xBBu8; sz.max(1)];
                    if sz == 0 {
                        qa_vsnprintf(0, null_mut(), c"abc-%s".as_ptr(), c"12345".as_ptr());
                        res.push("0:ok".to_string());
                    } else {
                        qa_vsnprintf(sz as c_int, buf.as_mut_ptr().cast(), c"abc-%s".as_ptr(), c"12345".as_ptr());
                        res.push(format!("{sz}:{}", hex(&buf)));
                    }
                }
                res.join(";")
            }
            "mprintf_and_vmprintf" => {
                let p1 = sqlite3_mprintf(c"%s|%.3s|%Q|%q|%w|%*d".as_ptr(), null::<c_char>(), null::<c_char>(), null::<c_char>(), c"x'y".as_ptr(), c"u\"v".as_ptr(), 5000 as c_int, 7 as c_int);
                let s1 = cstr_opt(p1).unwrap_or("None".into());
                if !p1.is_null() {
                    sqlite3_free(p1.cast());
                }
                let p2 = qa_vmprintf(c"vm=%d:%s".as_ptr(), -99 as c_int, c"ok".as_ptr());
                let s2 = cstr_opt(p2).unwrap_or("None".into());
                if !p2.is_null() {
                    sqlite3_free(p2.cast());
                }
                format!("{}:len={}|{s2}", &s1[..30], s1.len())
            }
            "snprintf_float_edges" => {
                let mut buf = [0u8; 256];
                let vals = [0.0f64, -0.0, 1.0, 0.1, 1e-5, 1e16, f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
                let mut out = Vec::new();
                for v in vals {
                    sqlite3_snprintf(256, buf.as_mut_ptr().cast(), c"%f|%e|%g|%#g|%.0f|%.15g".as_ptr(), v, v, v, v, v, v);
                    out.push(CStr::from_bytes_until_nul(&buf).unwrap().to_string_lossy().into_owned());
                }
                out.join(";")
            }
            "snprintf_int_edges" => {
                let mut buf = [0u8; 256];
                sqlite3_snprintf(
                    256,
                    buf.as_mut_ptr().cast(),
                    c"%d|%d|%d|%u|%lld|%lld|%llu|%05d|%.5d|%05.3d".as_ptr(),
                    0 as c_int,
                    i32::MIN,
                    i32::MAX,
                    u32::MAX,
                    i64::MIN,
                    i64::MAX,
                    u64::MAX,
                    -42 as c_int,
                    -42 as c_int,
                    42 as c_int,
                );
                CStr::from_bytes_until_nul(&buf).unwrap().to_string_lossy().into_owned()
            }
            "str_append_binary_nul" => {
                let s = sqlite3_str_new(null_mut());
                let raw = b"abc\0def";
                sqlite3_str_append(s, raw.as_ptr().cast(), raw.len() as c_int);
                let l1 = sqlite3_str_length(s);
                sqlite3_str_truncate(s, 3);
                let l2 = sqlite3_str_length(s);
                let fin = sqlite3_str_finish(s);
                let f = cstr_opt(fin).unwrap_or("None".into());
                if !fin.is_null() {
                    sqlite3_free(fin.cast());
                }
                format!("{l1}:{l2}:{f}")
            }
            "val_subtype_preserve_in_case_and_coalesce" => {
                let db = open_mem();
                sqlite3_create_function(db, c"sub_make".as_ptr(), 2, SQLITE_UTF8 | SQLITE_RESULT_SUBTYPE, null_mut(), Some(fn_sub_make), None, None);
                sqlite3_create_function(db, c"sub_read".as_ptr(), 1, SQLITE_UTF8 | SQLITE_SUBTYPE, null_mut(), Some(fn_sub_read), None, None);
                let r = fmt_rows(query_strs(
                    db,
                    "SELECT sub_read(CASE WHEN 1 THEN sub_make('x', 99) END), sub_read(COALESCE(NULL, sub_make('x', 99))), sub_read(IIF(1, sub_make('x', 99), 'y'))",
                ));
                sqlite3_close(db);
                r
            }
            "val_subtype_stripped_by_table_and_cast" => {
                let db = open_mem();
                sqlite3_create_function(db, c"sub_make".as_ptr(), 2, SQLITE_UTF8 | SQLITE_RESULT_SUBTYPE, null_mut(), Some(fn_sub_make), None, None);
                sqlite3_create_function(db, c"sub_read".as_ptr(), 1, SQLITE_UTF8 | SQLITE_SUBTYPE, null_mut(), Some(fn_sub_read), None, None);
                exec_ok(db, "CREATE TABLE t(v); INSERT INTO t VALUES (sub_make('123', 99))");
                let r = fmt_rows(query_strs(
                    db,
                    "SELECT sub_read(v), sub_read(CAST(sub_make('123', 99) AS TEXT)), sub_read(+sub_make(123, 99)) FROM t",
                ));
                sqlite3_close(db);
                r
            }
            "val_frombind_in_subquery_and_cte" => {
                let db = open_mem();
                sqlite3_create_function(db, c"fb".as_ptr(), 1, SQLITE_UTF8, null_mut(), Some(fn_frombind), None, None);
                let mut st = null_mut();
                sqlite3_prepare_v2(
                    db,
                    c"WITH c AS (SELECT ?1 AS a) SELECT fb(a), (SELECT fb(?1)) FROM c".as_ptr(),
                    -1,
                    &mut st,
                    null_mut(),
                );
                sqlite3_bind_int(st, 1, 7);
                sqlite3_step(st);
                let a = sqlite3_column_int(st, 0);
                let b = sqlite3_column_int(st, 1);
                sqlite3_finalize(st);
                sqlite3_close(db);
                format!("{a},{b}")
            }
            "val_dup_after_type_conversion" => {
                let db = open_mem();
                sqlite3_create_function(db, c"dac".as_ptr(), 1, SQLITE_UTF8, null_mut(), Some(fn_dup_after_conv), None, None);
                let r = fmt_rows(query_strs(db, "SELECT dac(42), dac(3.5)"));
                sqlite3_close(db);
                r
            }
            "str_truncate_and_append_cycle" => {
                let s = sqlite3_str_new(null_mut());
                for i in 0..30 {
                    sqlite3_str_appendf(s, c"[%040d]".as_ptr(), i as c_int);
                    if i % 3 == 2 {
                        let cur = sqlite3_str_length(s);
                        sqlite3_str_truncate(s, cur / 2);
                    }
                }
                let l = sqlite3_str_length(s);
                let fin = sqlite3_str_finish(s);
                let f = cstr_opt(fin).unwrap_or("None".into());
                if !fin.is_null() {
                    sqlite3_free(fin.cast());
                }
                format!("{l}:len={}:{}", f.len(), &f[..40.min(f.len())])
            }
            "snprintf_char_repeat_and_width" => {
                let mut buf = [0u8; 256];
                sqlite3_snprintf(
                    256,
                    buf.as_mut_ptr().cast(),
                    c"[%5c][%-5c][%*s][%.*s]".as_ptr(),
                    b'A' as c_int,
                    b'B' as c_int,
                    -6 as c_int,
                    c"hi".as_ptr(),
                    -1 as c_int,
                    c"hello".as_ptr(),
                );
                CStr::from_bytes_until_nul(&buf).unwrap().to_string_lossy().into_owned()
            }
            "str_appendf_error_sticky" => {
                let db = open_mem();
                sqlite3_limit(db, SQLITE_LIMIT_LENGTH, 10);
                let eff = sqlite3_limit(db, SQLITE_LIMIT_LENGTH, -1);
                let s = sqlite3_str_new(db);
                let big = CString::new(vec![b'a'; eff as usize + 5]).unwrap();
                sqlite3_str_appendall(s, big.as_ptr());
                let e1 = sqlite3_str_errcode(s);
                sqlite3_str_append(s, c"ok".as_ptr(), 2);
                let e2 = sqlite3_str_errcode(s);
                sqlite3_str_reset(s);
                let e3 = sqlite3_str_errcode(s);
                sqlite3_str_appendall(s, c"ok".as_ptr());
                let e4 = sqlite3_str_errcode(s);
                let l4 = sqlite3_str_length(s);
                sqlite3_str_free(s);
                sqlite3_close(db);
                format!("{e1},{e2},{e3},{e4},{l4}")
            }
            "val_subtype_json_integration" => {
                let db = open_mem();
                sqlite3_create_function(db, c"sub_make".as_ptr(), 2, SQLITE_UTF8 | SQLITE_RESULT_SUBTYPE, null_mut(), Some(fn_sub_make), None, None);
                sqlite3_create_function(db, c"sub_read".as_ptr(), 1, SQLITE_UTF8 | SQLITE_SUBTYPE, null_mut(), Some(fn_sub_read), None, None);
                let r = fmt_rows(query_strs(
                    db,
                    "SELECT json_array(sub_make('{\"k\":1}', 74)), json_array(sub_make('{\"k\":1}', 0)), sub_read(json_object('x', 1))",
                ));
                sqlite3_close(db);
                r
            }
            "str_finish_empty_and_reset" => {
                let s1 = sqlite3_str_new(null_mut());
                let f1 = sqlite3_str_finish(s1);
                let o1 = cstr_opt(f1).unwrap_or("None".into());
                if !f1.is_null() { sqlite3_free(f1.cast()); }

                let s2 = sqlite3_str_new(null_mut());
                sqlite3_str_appendall(s2, c"abc".as_ptr());
                sqlite3_str_reset(s2);
                let f2 = sqlite3_str_finish(s2);
                let o2 = cstr_opt(f2).unwrap_or("None".into());
                if !f2.is_null() { sqlite3_free(f2.cast()); }

                let s3 = sqlite3_str_new(null_mut());
                sqlite3_str_appendall(s3, c"xyz".as_ptr());
                sqlite3_str_truncate(s3, 0);
                let f3 = sqlite3_str_finish(s3);
                let o3 = cstr_opt(f3).unwrap_or("None".into());
                if !f3.is_null() { sqlite3_free(f3.cast()); }

                format!("{o1}|{o2}|{o3}")
            }
            "snprintf_edge_verbs" => {
                let mut buf = [0u8; 256];
                sqlite3_snprintf(
                    256,
                    buf.as_mut_ptr().cast(),
                    c"%#.0o|%.0d|%+05d|%hhd|%p|%*.*s".as_ptr(),
                    0 as c_int,
                    0 as c_int,
                    7 as c_int,
                    300 as c_int,
                    null::<c_void>(),
                    6 as c_int,
                    2 as c_int,
                    c"abcd".as_ptr(),
                );
                CStr::from_bytes_until_nul(&buf).unwrap().to_string_lossy().into_owned()
            }
            "val_subtype_cte_view_union" => {
                let db = open_mem();
                sqlite3_create_function(db, c"sub_make".as_ptr(), 2, SQLITE_UTF8 | SQLITE_RESULT_SUBTYPE, null_mut(), Some(fn_sub_make), None, None);
                sqlite3_create_function(db, c"sub_read".as_ptr(), 1, SQLITE_UTF8 | SQLITE_SUBTYPE, null_mut(), Some(fn_sub_read), None, None);
                exec_ok(db, "CREATE VIEW v AS SELECT sub_make('v', 55) AS x");
                let r = fmt_rows(query_strs(
                    db,
                    "WITH c AS (SELECT sub_make('c', 33) AS x) SELECT sub_read((SELECT x FROM c)), sub_read((SELECT x FROM v)), (SELECT group_concat(sub_read(x)) FROM (SELECT sub_make('u1', 11) AS x UNION ALL SELECT sub_make('u2', 22)))",
                ));
                sqlite3_close(db);
                r
            }
            "val_dup_pointer_value" => {
                unsafe extern "C" fn fn_mk_ptr(ctx: *mut sqlite3_context, _n: c_int, _a: *mut *mut sqlite3_value) {
                    let b = Box::into_raw(Box::new(123i32));
                    unsafe extern "C" fn d(p: *mut c_void) {
                        drop(Box::from_raw(p.cast::<i32>()));
                    }
                    sqlite3_result_pointer(ctx, b.cast(), c"myptr".as_ptr(), Some(d));
                }
                unsafe extern "C" fn fn_dup_ptr(ctx: *mut sqlite3_context, _n: c_int, args: *mut *mut sqlite3_value) {
                    let v = *args;
                    let orig_some = !sqlite3_value_pointer(v, c"myptr".as_ptr()).is_null();
                    let dup = sqlite3_value_dup(v);
                    let dup_ty = sqlite3_value_type(dup);
                    let dup_some = !sqlite3_value_pointer(dup, c"myptr".as_ptr()).is_null();
                    sqlite3_value_free(dup);
                    let cs = CString::new(format!("{orig_some},{dup_ty},{dup_some}")).unwrap();
                    sqlite3_result_text(ctx, cs.as_ptr(), cs.as_bytes().len() as c_int, SQLITE_TRANSIENT());
                }
                let db = open_mem();
                sqlite3_create_function(db, c"mkp".as_ptr(), 0, SQLITE_UTF8, null_mut(), Some(fn_mk_ptr), None, None);
                sqlite3_create_function(db, c"dupp".as_ptr(), 1, SQLITE_UTF8, null_mut(), Some(fn_dup_ptr), None, None);
                let r = fmt_rows(query_strs(db, "SELECT dupp(mkp())"));
                sqlite3_close(db);
                r
            }
            "str_vappendf_vmprintf_vsnprintf_floats" => {
                let s = sqlite3_str_new(null_mut());
                qa_str_vappendf(s, c"%d:%.2f:%g:%s".as_ptr(), 7 as c_int, 3.14159f64, -0.00025f64, c"ok".as_ptr());
                let fin = sqlite3_str_finish(s);
                let o1 = cstr_opt(fin).unwrap_or_default();
                if !fin.is_null() { sqlite3_free(fin.cast()); }

                let m = qa_vmprintf(c"%.3f|%e|%s".as_ptr(), -12.5f64, 1500.0f64, c"xy".as_ptr());
                let o2 = cstr_opt(m).unwrap_or_default();
                if !m.is_null() { sqlite3_free(m.cast()); }

                let mut buf = [0u8; 64];
                qa_vsnprintf(64, buf.as_mut_ptr().cast(), c"%+07.2f|%s".as_ptr(), 4.5f64, c"z".as_ptr());
                let o3 = CStr::from_bytes_until_nul(&buf).unwrap().to_string_lossy().into_owned();
                format!("{o1}||{o2}||{o3}")
            }
            _ => unreachable!(),
        };
        Some(out)
    }
}
