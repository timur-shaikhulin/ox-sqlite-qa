#![allow(dead_code, non_snake_case)]
use crate::c_ext::*;
use crate::util::*;
use libsqlite3_sys::*;
use std::collections::BTreeMap;
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};

const OK: i32 = SQLITE_OK;

pub const CASES: &[&str] = &[
    "control_vtab_series",
    "mod_v2_destructor_on_close",
    "mod_v2_replace_same_name",
    "mod_v1_create_module_table",
    "mod_drop_modules_keep_and_all",
    "mod_eponymous_only",
    "mod_xcreate_args_and_errors",
    "mod_xconnect_reuse_and_err",
    "mod_declare_vtab_errors",
    "bestindex_constraints_and_omit",
    "bestindex_idxnum_and_idxstr_free",
    "bestindex_orderby_consumed",
    "bestindex_orderby_not_consumed",
    "bestindex_colused_bitmask_70_cols",
    "bestindex_idxflags_scan_unique",
    "bestindex_vtab_in_all_at_once",
    "bestindex_vtab_in_null_and_empty",
    "bestindex_vtab_in_disabled_with_zero",
    "bestindex_vtab_in_error_non_in",
    "bestindex_vtab_rhs_value_literals",
    "bestindex_vtab_rhs_value_unavailable",
    "bestindex_vtab_distinct_modes",
    "bestindex_vtab_collation_builtins_and_custom",
    "bestindex_constraint_retry_and_err",
    "bestindex_limit_offset_and_pattern_ops",
    "xfilter_error_and_zerrmsg",
    "xnext_and_xcolumn_errors",
    "xcolumn_all_types_and_zeroblob",
    "xrowid_negative_and_64bit",
    "xupdate_insert_auto_and_explicit_rowid",
    "xupdate_update_nochange_and_rowid_change",
    "xupdate_delete_and_last_insert_rowid",
    "xupdate_on_conflict_all_modes",
    "xupdate_constraint_support_behavior",
    "xupdate_returning_clause",
    "xupdate_without_rowid_vtab",
    "vtab_tx_begin_sync_commit_rollback",
    "vtab_tx_sync_and_begin_errors",
    "vtab_savepoints_nested_and_autocommit",
    "vtab_savepoint_error_propagation",
    "vtab_rename_success_and_error",
    "vtab_shadow_name_defensive",
    "vtab_integrity_v4_ok_and_corrupt",
    "vtab_config_innocuous_directonly_misuse",
    "vtab_config_uses_all_schemas",
    "vtab_xdestroy_error_keeps_table",
    "vtab_savepoint_and_release_errors",
    "bestindex_idxstr_static_and_argv_order",
    "vtab_hidden_columns_and_declare",
    "vtab_xintegrity_error_rc",
    "vtab_joins_cte_subquery_and_reentrant",
];

#[derive(Clone)]
struct RowData {
    a: i64,
    b: String,
}

#[derive(Default)]
struct MemStore {
    rows: BTreeMap<i64, RowData>,
    next_id: i64,
    snapshot: Option<BTreeMap<i64, RowData>>,
    savepoints: BTreeMap<i32, BTreeMap<i64, RowData>>,
}

#[derive(Default, Clone)]
struct MemOpts {
    schema: &'static str,
    constraint_support: bool,
    fail_begin: bool,
    fail_sync: bool,
    fail_sync_flag: Option<Arc<std::sync::atomic::AtomicBool>>,
    fail_destroy: bool,
    fail_savepoint: Option<i32>,
    fail_release: Option<i32>,
    fail_rollback_to: Option<i32>,
    fail_rename: bool,
    innocuous: bool,
    directonly: bool,
    uses_all_schemas: bool,
    integrity_err: Option<&'static str>,
    integrity_rc: i32,
    omit_eq_a: bool,
    use_nochange: bool,
    // custom hooks
    case_tag: &'static str,
}

struct ModEnv {
    db: *mut sqlite3,
    log: Arc<Mutex<Vec<String>>>,
    store: Arc<Mutex<MemStore>>,
    opts: MemOpts,
    drop_tag: Option<&'static str>,
    calls: Arc<Mutex<i32>>,
}

#[repr(C)]
struct MyVTab {
    base: sqlite3_vtab,
    env: *const ModEnv,
    series_n: i64,
}

#[repr(C)]
struct MyCursor {
    base: sqlite3_vtab_cursor,
    vtab: *mut MyVTab,
    rows: *mut Vec<(i64, RowData)>,
    idx: usize,
    series_i: i64,
    series_n: i64,
}

unsafe extern "C" fn drop_mod_env(p: *mut c_void) {
    if !p.is_null() {
        let env = Box::from_raw(p.cast::<ModEnv>());
        if let Some(tag) = env.drop_tag {
            env.log.lock().unwrap().push(tag.to_string());
        }
    }
}

unsafe fn alloc_vtab(env: *const ModEnv, series_n: i64) -> *mut sqlite3_vtab {
    let p = sqlite3_malloc64(std::mem::size_of::<MyVTab>() as u64).cast::<MyVTab>();
    std::ptr::write_bytes(p, 0, 1);
    (*p).env = env;
    (*p).series_n = series_n;
    p.cast()
}

unsafe fn free_vtab(vt: *mut sqlite3_vtab) -> i32 {
    sqlite3_free(vt.cast());
    OK
}

unsafe extern "C" fn mem_connect(
    db: *mut sqlite3,
    p_aux: *mut c_void,
    _argc: c_int,
    _argv: *const *const c_char,
    pp_vtab: *mut *mut sqlite3_vtab,
    _pz_err: *mut *mut c_char,
) -> c_int {
    let env = &*p_aux.cast::<ModEnv>();
    let sch = if env.opts.schema.is_empty() {
        "CREATE TABLE x(a INTEGER, b TEXT)"
    } else {
        env.opts.schema
    };
    let csch = CString::new(sch).unwrap();
    let rc = sqlite3_declare_vtab(db, csch.as_ptr());
    if rc != OK {
        return rc;
    }
    if env.opts.constraint_support {
        sqlite3_vtab_config(db, SQLITE_VTAB_CONSTRAINT_SUPPORT, 1 as c_int);
    }
    if env.opts.innocuous {
        sqlite3_vtab_config(db, SQLITE_VTAB_INNOCUOUS);
    }
    if env.opts.directonly {
        sqlite3_vtab_config(db, SQLITE_VTAB_DIRECTONLY);
    }
    if env.opts.uses_all_schemas {
        sqlite3_vtab_config(db, SQLITE_VTAB_USES_ALL_SCHEMAS);
    }
    *pp_vtab = alloc_vtab(p_aux.cast(), 0);
    env.log.lock().unwrap().push("connect".into());
    OK
}

unsafe extern "C" fn mem_disconnect(vt: *mut sqlite3_vtab) -> c_int {
    let mv = &*vt.cast::<MyVTab>();
    (*mv.env).log.lock().unwrap().push("disconnect".into());
    free_vtab(vt)
}

unsafe extern "C" fn mem_destroy(vt: *mut sqlite3_vtab) -> c_int {
    let mv = &mut *vt.cast::<MyVTab>();
    let env = &*mv.env;
    env.log.lock().unwrap().push("destroy".into());
    if env.opts.fail_destroy {
        mv.base.zErrMsg = alloc_cstr("destroy refused");
        return SQLITE_ERROR;
    }
    free_vtab(vt)
}

unsafe extern "C" fn mem_best_index(vt: *mut sqlite3_vtab, info: *mut sqlite3_index_info) -> c_int {
    let mv = &*vt.cast::<MyVTab>();
    let env = &*mv.env;
    let info_r = &mut *info;
    let n = info_r.nConstraint;
    match env.opts.case_tag {
        "bestindex_constraints_and_omit" => {
            let mut list = Vec::new();
            let mut argv = 0;
            for i in 0..n as usize {
                let c = &*info_r.aConstraint.add(i);
                list.push(format!("{}:{}:{}", c.iColumn, c.op, c.usable));
                if c.usable != 0 && c.iColumn == 0 && c.op == SQLITE_INDEX_CONSTRAINT_EQ as u8 {
                    let u = &mut *info_r.aConstraintUsage.add(i);
                    argv += 1;
                    u.argvIndex = argv;
                    u.omit = 1;
                    info_r.idxNum = 99;
                }
            }
            list.sort();
            env.log.lock().unwrap().push(list.join(","));
            OK
        }
        "bestindex_idxnum_and_idxstr_free" => {
            info_r.idxNum = 42;
            info_r.idxStr = alloc_cstr("plan_42_tag");
            info_r.needToFreeIdxStr = 1;
            OK
        }
        "bestindex_orderby_consumed" | "bestindex_orderby_not_consumed" => {
            let consume = env.opts.case_tag == "bestindex_orderby_consumed";
            for i in 0..info_r.nOrderBy as usize {
                let o = &*info_r.aOrderBy.add(i);
                env.log.lock().unwrap().push(format!("{}:{}", o.iColumn, o.desc));
            }
            if consume && info_r.nOrderBy > 0 {
                info_r.orderByConsumed = 1;
            }
            OK
        }
        "bestindex_vtab_in_all_at_once" | "bestindex_vtab_in_null_and_empty" | "bestindex_vtab_in_disabled_with_zero" => {
            for i in 0..n {
                let c = &*info_r.aConstraint.add(i as usize);
                if c.usable != 0 && c.iColumn == 0 && c.op == SQLITE_INDEX_CONSTRAINT_EQ as u8 {
                    let probe = sqlite3_vtab_in(info, i, -1);
                    let res = if env.opts.case_tag == "bestindex_vtab_in_disabled_with_zero" {
                        let _ = sqlite3_vtab_in(info, i, 1);
                        sqlite3_vtab_in(info, i, 0);
                        0
                    } else {
                        sqlite3_vtab_in(info, i, 1)
                    };
                    env.log.lock().unwrap().push(format!("in_probe={probe},res={res}"));
                    let u = &mut *info_r.aConstraintUsage.add(i as usize);
                    u.argvIndex = 1;
                    u.omit = 1;
                    info_r.idxNum = if env.opts.case_tag == "bestindex_vtab_in_disabled_with_zero" { 2 } else { 1 };
                }
            }
            OK
        }
        "bestindex_vtab_distinct_modes" => {
            let d = sqlite3_vtab_distinct(info);
            env.log.lock().unwrap().push(d.to_string());
            OK
        }
        "bestindex_vtab_collation_builtins_and_custom" => {
            let mut out = Vec::new();
            for i in 0..n {
                let p = sqlite3_vtab_collation(info, i);
                out.push(cstr_opt(p).unwrap_or_else(|| "NONE".into()));
            }
            out.sort();
            env.log.lock().unwrap().push(out.join(","));
            OK
        }
        "bestindex_constraint_retry_and_err" => {
            *env.calls.lock().unwrap() += 1;
            for i in 0..n {
                let c = &*info_r.aConstraint.add(i as usize);
                if c.usable != 0 && c.op == SQLITE_INDEX_CONSTRAINT_EQ as u8 {
                    let mut val: *mut sqlite3_value = null_mut();
                    if sqlite3_vtab_rhs_value(info, i, &mut val) == SQLITE_OK && !val.is_null() {
                        if sqlite3_value_int64(val) == 999 {
                            (*vt).zErrMsg = alloc_cstr("bestindex refused 999");
                            return SQLITE_ERROR;
                        }
                    }
                    return SQLITE_CONSTRAINT;
                }
            }
            OK
        }
        "bestindex_limit_offset_and_pattern_ops" => {
            let mut list = Vec::new();
            for i in 0..n as usize {
                let c = &*info_r.aConstraint.add(i);
                if c.usable != 0 {
                    list.push(format!("{}:{}", c.iColumn, c.op));
                }
            }
            list.sort();
            env.log.lock().unwrap().push(list.join(","));
            OK
        }
        _ => {
            let mut argv_idx = 0;
            for i in 0..n as usize {
                let c = &*info_r.aConstraint.add(i);
                if c.usable != 0 && c.iColumn == 0 && c.op == SQLITE_INDEX_CONSTRAINT_EQ as u8 && env.opts.omit_eq_a {
                    let u = &mut *info_r.aConstraintUsage.add(i);
                    argv_idx += 1;
                    u.argvIndex = argv_idx;
                    u.omit = 1;
                    info_r.idxNum = 1;
                }
            }
            if env.opts.case_tag == "bestindex_idxflags_scan_unique" && info_r.idxNum == 1 {
                info_r.idxFlags = SQLITE_INDEX_SCAN_UNIQUE;
            }
            info_r.estimatedCost = 10.0;
            info_r.estimatedRows = 10;
            OK
        }
    }
}

unsafe extern "C" fn mem_open(vt: *mut sqlite3_vtab, pp_cur: *mut *mut sqlite3_vtab_cursor) -> c_int {
    let p = sqlite3_malloc64(std::mem::size_of::<MyCursor>() as u64).cast::<MyCursor>();
    std::ptr::write_bytes(p, 0, 1);
    (*p).vtab = vt.cast();
    (*p).rows = Box::into_raw(Box::new(Vec::new()));
    *pp_cur = p.cast();
    OK
}

unsafe extern "C" fn mem_close(cur: *mut sqlite3_vtab_cursor) -> c_int {
    let mc = cur.cast::<MyCursor>();
    if !(*mc).rows.is_null() {
        drop(Box::from_raw((*mc).rows));
    }
    sqlite3_free(cur.cast());
    OK
}

unsafe extern "C" fn mem_filter(
    cur: *mut sqlite3_vtab_cursor,
    idx: c_int,
    idx_str: *const c_char,
    argc: c_int,
    argv: *mut *mut sqlite3_value,
) -> c_int {
    let mc = &mut *cur.cast::<MyCursor>();
    let env = &*(*mc.vtab).env;
    if env.opts.case_tag == "xfilter_error_and_zerrmsg" {
        (*mc.vtab).base.zErrMsg = alloc_cstr("filter failed cleanly");
        return SQLITE_ERROR;
    }
    if env.opts.case_tag == "bestindex_idxnum_and_idxstr_free" {
        let s = cstr_opt(idx_str).unwrap_or_else(|| "NONE".into());
        env.log.lock().unwrap().push(format!("{idx}:{s}"));
    }
    if env.opts.case_tag == "bestindex_vtab_in_error_non_in" && argc > 0 {
        let mut out: *mut sqlite3_value = null_mut();
        let rc = sqlite3_vtab_in_first(*argv, &mut out);
        env.log.lock().unwrap().push(format!("in_first=Err({rc})"));
    }
    if matches!(
        env.opts.case_tag,
        "bestindex_vtab_in_all_at_once" | "bestindex_vtab_in_null_and_empty" | "bestindex_vtab_in_disabled_with_zero"
    ) {
        let mut vals = Vec::new();
        if idx == 1 && argc > 0 {
            let mut v: *mut sqlite3_value = null_mut();
            let mut rc = sqlite3_vtab_in_first(*argv, &mut v);
            while rc == SQLITE_OK && !v.is_null() {
                if sqlite3_value_type(v) == SQLITE_NULL {
                    env.log.lock().unwrap().push("elem:NULL".into());
                } else {
                    let x = sqlite3_value_int64(v);
                    env.log.lock().unwrap().push(format!("elem:{x}"));
                    vals.push(x);
                }
                v = null_mut();
                rc = sqlite3_vtab_in_next(*argv, &mut v);
            }
            assert_eq!(rc, SQLITE_DONE);
        } else if idx == 2 && argc > 0 {
            let x = sqlite3_value_int64(*argv);
            env.log.lock().unwrap().push(format!("one:{x}"));
            vals.push(x);
        }
        let st = env.store.lock().unwrap();
        *mc.rows = st
            .rows
            .iter()
            .filter(|(_, r)| vals.contains(&r.a))
            .map(|(&k, r)| (k, r.clone()))
            .collect();
        mc.idx = 0;
        return OK;
    }

    let st = env.store.lock().unwrap();
    let rows: Vec<(i64, RowData)> = if idx == 1 && argc > 0 {
        let target = sqlite3_value_int64(*argv);
        st.rows
            .iter()
            .filter(|(_, r)| r.a == target)
            .map(|(&k, r)| (k, r.clone()))
            .collect()
    } else {
        st.rows.iter().map(|(&k, r)| (k, r.clone())).collect()
    };
    *mc.rows = rows;
    mc.idx = 0;
    OK
}

unsafe extern "C" fn mem_next(cur: *mut sqlite3_vtab_cursor) -> c_int {
    let mc = &mut *cur.cast::<MyCursor>();
    let env = &*(*mc.vtab).env;
    if env.opts.case_tag == "xnext_and_xcolumn_errors" {
        return SQLITE_IOERR;
    }
    mc.idx += 1;
    OK
}

unsafe extern "C" fn mem_eof(cur: *mut sqlite3_vtab_cursor) -> c_int {
    let mc = &*cur.cast::<MyCursor>();
    (mc.idx >= (*mc.rows).len()) as c_int
}

unsafe extern "C" fn mem_column(
    cur: *mut sqlite3_vtab_cursor,
    ctx: *mut sqlite3_context,
    col: c_int,
) -> c_int {
    let mc = &*cur.cast::<MyCursor>();
    let env = &*(*mc.vtab).env;
    if env.opts.case_tag == "xnext_and_xcolumn_errors" {
        if col == 1 {
            sqlite3_result_error(ctx, c"bad column 1".as_ptr(), -1);
            return SQLITE_ERROR;
        }
        sqlite3_result_int64(ctx, 42);
        return OK;
    }
    if env.opts.use_nochange && col == 1 && sqlite3_vtab_nochange(ctx) != 0 {
        env.log.lock().unwrap().push("xcol_nochange".into());
        return OK;
    }
    let rows = &*mc.rows;
    let row = &rows[mc.idx].1;
    if col == 0 {
        sqlite3_result_int64(ctx, row.a);
    } else {
        sqlite3_result_text(
            ctx,
            row.b.as_ptr().cast(),
            row.b.len() as c_int,
            SQLITE_TRANSIENT(),
        );
    }
    OK
}

unsafe extern "C" fn mem_rowid(cur: *mut sqlite3_vtab_cursor, rowid: *mut sqlite3_int64) -> c_int {
    let mc = &*cur.cast::<MyCursor>();
    let rows = &*mc.rows;
    *rowid = rows[mc.idx].0;
    OK
}

unsafe extern "C" fn mem_update(
    vt: *mut sqlite3_vtab,
    argc: c_int,
    argv: *mut *mut sqlite3_value,
    p_rowid: *mut sqlite3_int64,
) -> c_int {
    let mv = &*vt.cast::<MyVTab>();
    let env = &*mv.env;
    if matches!(
        env.opts.case_tag,
        "xupdate_on_conflict_all_modes" | "xupdate_constraint_support_behavior"
    ) {
        if argc == 1 {
            return OK;
        }
        let c = sqlite3_vtab_on_conflict(env.db);
        env.log.lock().unwrap().push(c.to_string());
        let a = sqlite3_value_int64(*argv.add(2));
        let b = cstr_opt(sqlite3_value_text(*argv.add(3)).cast()).unwrap_or_default();
        let mut st = env.store.lock().unwrap();
        if let Some((&dup_k, _)) = st.rows.iter().find(|(_, r)| r.a == a) {
            if c == SQLITE_REPLACE {
                st.rows.remove(&dup_k);
            } else if c == SQLITE_IGNORE {
                return OK;
            } else {
                return SQLITE_CONSTRAINT;
            }
        }
        st.next_id += 1;
        let rid = st.next_id;
        st.rows.insert(rid, RowData { a, b });
        *p_rowid = rid;
        return OK;
    }

    let mut st = env.store.lock().unwrap();
    if argc == 1 {
        let old_id = sqlite3_value_int64(*argv);
        st.rows.remove(&old_id);
        return OK;
    }
    let old_ty = sqlite3_value_type(*argv);
    let new_ty = sqlite3_value_type(*argv.add(1));
    let a = sqlite3_value_int64(*argv.add(2));
    let b_nc = if env.opts.use_nochange {
        sqlite3_value_nochange(*argv.add(3))
    } else {
        0
    };
    let b_str = if b_nc != 0 {
        env.log.lock().unwrap().push("xupd_nochange".into());
        let old_id = sqlite3_value_int64(*argv);
        st.rows.get(&old_id).map(|r| r.b.clone()).unwrap_or_default()
    } else {
        cstr_opt(sqlite3_value_text(*argv.add(3)).cast()).unwrap_or_default()
    };
    if old_ty == SQLITE_NULL {
        let rid = if new_ty == SQLITE_NULL {
            st.next_id += 1;
            st.next_id
        } else {
            let r = sqlite3_value_int64(*argv.add(1));
            if r > st.next_id {
                st.next_id = r;
            }
            r
        };
        st.rows.insert(rid, RowData { a, b: b_str });
        *p_rowid = rid;
        OK
    } else {
        let old_id = sqlite3_value_int64(*argv);
        let new_id = if new_ty == SQLITE_NULL {
            old_id
        } else {
            sqlite3_value_int64(*argv.add(1))
        };
        st.rows.remove(&old_id);
        st.rows.insert(new_id, RowData { a, b: b_str });
        *p_rowid = new_id;
        OK
    }
}

unsafe extern "C" fn mem_begin(vt: *mut sqlite3_vtab) -> c_int {
    let mv = &mut *vt.cast::<MyVTab>();
    let env = &*mv.env;
    env.log.lock().unwrap().push("xBegin".into());
    if env.opts.fail_begin {
        mv.base.zErrMsg = alloc_cstr("begin refused");
        return SQLITE_ERROR;
    }
    let mut st = env.store.lock().unwrap();
    st.snapshot = Some(st.rows.clone());
    OK
}

unsafe extern "C" fn mem_sync(vt: *mut sqlite3_vtab) -> c_int {
    let mv = &mut *vt.cast::<MyVTab>();
    let env = &*mv.env;
    env.log.lock().unwrap().push("xSync".into());
    let should_fail = env.opts.fail_sync
        || env
            .opts
            .fail_sync_flag
            .as_ref()
            .is_some_and(|f| f.load(std::sync::atomic::Ordering::Relaxed));
    if should_fail {
        mv.base.zErrMsg = alloc_cstr("sync failed");
        return SQLITE_ERROR;
    }
    OK
}

unsafe extern "C" fn mem_commit(vt: *mut sqlite3_vtab) -> c_int {
    let mv = &*vt.cast::<MyVTab>();
    let env = &*mv.env;
    env.log.lock().unwrap().push("xCommit".into());
    let mut st = env.store.lock().unwrap();
    st.snapshot = None;
    st.savepoints.clear();
    OK
}

unsafe extern "C" fn mem_rollback(vt: *mut sqlite3_vtab) -> c_int {
    let mv = &*vt.cast::<MyVTab>();
    let env = &*mv.env;
    env.log.lock().unwrap().push("xRollback".into());
    let mut st = env.store.lock().unwrap();
    if let Some(snap) = st.snapshot.take() {
        st.rows = snap;
    }
    st.savepoints.clear();
    OK
}

unsafe extern "C" fn mem_rename(vt: *mut sqlite3_vtab, z_new: *const c_char) -> c_int {
    let mv = &mut *vt.cast::<MyVTab>();
    let env = &*mv.env;
    let n = cstr_opt(z_new).unwrap_or_default();
    env.log.lock().unwrap().push(format!("xRename:{n}"));
    if env.opts.fail_rename {
        mv.base.zErrMsg = alloc_cstr("rename refused");
        return SQLITE_ERROR;
    }
    OK
}

unsafe extern "C" fn mem_savepoint(vt: *mut sqlite3_vtab, sp: c_int) -> c_int {
    let mv = &*vt.cast::<MyVTab>();
    let env = &*mv.env;
    env.log.lock().unwrap().push(format!("xSavepoint:{sp}"));
    if env.opts.fail_savepoint == Some(sp) {
        return SQLITE_ERROR;
    }
    let mut st = env.store.lock().unwrap();
    let cur = st.rows.clone();
    st.savepoints.insert(sp, cur);
    OK
}

unsafe extern "C" fn mem_release(vt: *mut sqlite3_vtab, sp: c_int) -> c_int {
    let mv = &*vt.cast::<MyVTab>();
    let env = &*mv.env;
    env.log.lock().unwrap().push(format!("xRelease:{sp}"));
    if env.opts.fail_release == Some(sp) {
        return SQLITE_ERROR;
    }
    let mut st = env.store.lock().unwrap();
    st.savepoints.retain(|&k, _| k < sp);
    OK
}

unsafe extern "C" fn mem_rollback_to(vt: *mut sqlite3_vtab, sp: c_int) -> c_int {
    let mv = &*vt.cast::<MyVTab>();
    let env = &*mv.env;
    env.log.lock().unwrap().push(format!("xRollbackTo:{sp}"));
    if env.opts.fail_rollback_to == Some(sp) {
        return SQLITE_ERROR;
    }
    let mut st = env.store.lock().unwrap();
    if let Some(snap) = st.savepoints.get(&sp).cloned() {
        st.rows = snap;
    }
    st.savepoints.retain(|&k, _| k <= sp);
    OK
}

unsafe extern "C" fn mem_shadow_name(name: *const c_char) -> c_int {
    let s = cstr_opt(name).unwrap_or_default();
    if s == "shadow" || s == "data" { 1 } else { 0 }
}

unsafe extern "C" fn mem_integrity(
    vt: *mut sqlite3_vtab,
    z_schema: *const c_char,
    z_tab: *const c_char,
    _m_flags: c_int,
    pz_err: *mut *mut c_char,
) -> c_int {
    let mv = &*vt.cast::<MyVTab>();
    let env = &*mv.env;
    let s = cstr_opt(z_schema).unwrap_or_default();
    let t = cstr_opt(z_tab).unwrap_or_default();
    env.log.lock().unwrap().push(format!("xIntegrity:{s}.{t}"));
    if let Some(msg) = env.opts.integrity_err {
        *pz_err = alloc_cstr(msg);
    }
    env.opts.integrity_rc
}

fn mem_module_raw() -> sqlite3_module {
    sqlite3_module {
        iVersion: 4,
        xCreate: Some(mem_connect),
        xConnect: Some(mem_connect),
        xBestIndex: Some(mem_best_index),
        xDisconnect: Some(mem_disconnect),
        xDestroy: Some(mem_destroy),
        xOpen: Some(mem_open),
        xClose: Some(mem_close),
        xFilter: Some(mem_filter),
        xNext: Some(mem_next),
        xEof: Some(mem_eof),
        xColumn: Some(mem_column),
        xRowid: Some(mem_rowid),
        xUpdate: Some(mem_update),
        xBegin: Some(mem_begin),
        xSync: Some(mem_sync),
        xCommit: Some(mem_commit),
        xRollback: Some(mem_rollback),
        xFindFunction: None,
        xRename: Some(mem_rename),
        xSavepoint: Some(mem_savepoint),
        xRelease: Some(mem_release),
        xRollbackTo: Some(mem_rollback_to),
        xShadowName: Some(mem_shadow_name),
        xIntegrity: Some(mem_integrity),
    }
}

static MEM_MOD: sqlite3_module = sqlite3_module {
    iVersion: 4,
    xCreate: Some(mem_connect),
    xConnect: Some(mem_connect),
    xBestIndex: Some(mem_best_index),
    xDisconnect: Some(mem_disconnect),
    xDestroy: Some(mem_destroy),
    xOpen: Some(mem_open),
    xClose: Some(mem_close),
    xFilter: Some(mem_filter),
    xNext: Some(mem_next),
    xEof: Some(mem_eof),
    xColumn: Some(mem_column),
    xRowid: Some(mem_rowid),
    xUpdate: Some(mem_update),
    xBegin: Some(mem_begin),
    xSync: Some(mem_sync),
    xCommit: Some(mem_commit),
    xRollback: Some(mem_rollback),
    xFindFunction: None,
    xRename: Some(mem_rename),
    xSavepoint: Some(mem_savepoint),
    xRelease: Some(mem_release),
    xRollbackTo: Some(mem_rollback_to),
    xShadowName: Some(mem_shadow_name),
    xIntegrity: Some(mem_integrity),
};

// Series module
unsafe extern "C" fn ser_connect(
    db: *mut sqlite3,
    p_aux: *mut c_void,
    argc: c_int,
    argv: *const *const c_char,
    pp_vtab: *mut *mut sqlite3_vtab,
    pz_err: *mut *mut c_char,
) -> c_int {
    let env = &*p_aux.cast::<ModEnv>();
    let n = if argc > 3 {
        cstr_opt(*argv.add(3)).and_then(|s| s.trim().parse::<i64>().ok())
    } else {
        None
    };
    let Some(n) = n else {
        *pz_err = alloc_cstr("series: need integer");
        return SQLITE_ERROR;
    };
    let rc = sqlite3_declare_vtab(db, c"CREATE TABLE x(value INTEGER)".as_ptr());
    if rc != OK {
        return rc;
    }
    *pp_vtab = alloc_vtab(p_aux.cast(), n);
    env.log.lock().unwrap().push(format!("series_connect:{n}"));
    OK
}

unsafe extern "C" fn ser_best_index(_vt: *mut sqlite3_vtab, info: *mut sqlite3_index_info) -> c_int {
    (*info).estimatedCost = 5.0;
    (*info).estimatedRows = 5;
    OK
}

unsafe extern "C" fn ser_disconnect(vt: *mut sqlite3_vtab) -> c_int {
    let mv = &*vt.cast::<MyVTab>();
    (*mv.env).log.lock().unwrap().push("series_disconnect".into());
    free_vtab(vt)
}

unsafe extern "C" fn ser_destroy(vt: *mut sqlite3_vtab) -> c_int {
    let mv = &*vt.cast::<MyVTab>();
    (*mv.env).log.lock().unwrap().push("series_destroy".into());
    free_vtab(vt)
}

unsafe extern "C" fn ser_open(vt: *mut sqlite3_vtab, pp_cur: *mut *mut sqlite3_vtab_cursor) -> c_int {
    let mv = &*vt.cast::<MyVTab>();
    let p = sqlite3_malloc64(std::mem::size_of::<MyCursor>() as u64).cast::<MyCursor>();
    std::ptr::write_bytes(p, 0, 1);
    (*p).vtab = vt.cast();
    (*p).series_n = mv.series_n;
    *pp_cur = p.cast();
    OK
}

unsafe extern "C" fn ser_close(cur: *mut sqlite3_vtab_cursor) -> c_int {
    sqlite3_free(cur.cast());
    OK
}

unsafe extern "C" fn ser_filter(
    cur: *mut sqlite3_vtab_cursor,
    _idx: c_int,
    _idx_str: *const c_char,
    _argc: c_int,
    _argv: *mut *mut sqlite3_value,
) -> c_int {
    (*cur.cast::<MyCursor>()).series_i = 1;
    OK
}

unsafe extern "C" fn ser_next(cur: *mut sqlite3_vtab_cursor) -> c_int {
    (*cur.cast::<MyCursor>()).series_i += 1;
    OK
}

unsafe extern "C" fn ser_eof(cur: *mut sqlite3_vtab_cursor) -> c_int {
    let mc = &*cur.cast::<MyCursor>();
    (mc.series_i > mc.series_n) as c_int
}

unsafe extern "C" fn ser_column(
    cur: *mut sqlite3_vtab_cursor,
    ctx: *mut sqlite3_context,
    _col: c_int,
) -> c_int {
    let mc = &*cur.cast::<MyCursor>();
    sqlite3_result_int64(ctx, mc.series_i);
    OK
}

unsafe extern "C" fn ser_rowid(cur: *mut sqlite3_vtab_cursor, rowid: *mut sqlite3_int64) -> c_int {
    *rowid = (*cur.cast::<MyCursor>()).series_i;
    OK
}

static SER_MOD: sqlite3_module = sqlite3_module {
    iVersion: 1,
    xCreate: Some(ser_connect),
    xConnect: Some(ser_connect),
    xBestIndex: Some(ser_best_index),
    xDisconnect: Some(ser_disconnect),
    xDestroy: Some(ser_destroy),
    xOpen: Some(ser_open),
    xClose: Some(ser_close),
    xFilter: Some(ser_filter),
    xNext: Some(ser_next),
    xEof: Some(ser_eof),
    xColumn: Some(ser_column),
    xRowid: Some(ser_rowid),
    xUpdate: None,
    xBegin: None,
    xSync: None,
    xCommit: None,
    xRollback: None,
    xFindFunction: None,
    xRename: None,
    xSavepoint: None,
    xRelease: None,
    xRollbackTo: None,
    xShadowName: None,
    xIntegrity: None,
};

static SER_MOD_EPO: sqlite3_module = sqlite3_module {
    xCreate: None,
    ..SER_MOD
};

unsafe fn make_env(
    db: *mut sqlite3,
    log: Arc<Mutex<Vec<String>>>,
    store: Arc<Mutex<MemStore>>,
    opts: MemOpts,
    drop_tag: Option<&'static str>,
) -> *mut c_void {
    Box::into_raw(Box::new(ModEnv {
        db,
        log,
        store,
        opts,
        drop_tag,
        calls: Arc::new(Mutex::new(0)),
    }))
    .cast()
}

pub fn run(case: &str, _dir: &Path) -> Option<String> {
    unsafe { run_inner(case) }
}

unsafe fn run_inner(case: &str) -> Option<String> {
    let out = match case {
        "control_vtab_series" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let env = make_env(db, log.clone(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"s".as_ptr(), &SER_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING s(4)");
            let r = fmt_rows(query_strs(db, "SELECT value, rowid FROM t WHERE value >= 2"));
            exec_ok(db, "DROP TABLE t");
            assert_eq!(sqlite3_close(db), OK);
            format!("{r} | {}", log.lock().unwrap().join(","))
        }

        "mod_v2_destructor_on_close" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let env = make_env(db, log.clone(), Default::default(), MemOpts::default(), Some("mod_drop"));
            assert_eq!(sqlite3_create_module_v2(db, c"s".as_ptr(), &SER_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING s(2)");
            let r = fmt_rows(query_strs(db, "SELECT sum(value) FROM t"));
            assert_eq!(sqlite3_close(db), OK);
            format!("{r} | {}", log.lock().unwrap().join(","))
        }

        "mod_v2_replace_same_name" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let e1 = make_env(db, log.clone(), Default::default(), MemOpts::default(), Some("drop_m1"));
            let e2 = make_env(db, log.clone(), Default::default(), MemOpts::default(), Some("drop_m2"));
            assert_eq!(sqlite3_create_module_v2(db, c"s".as_ptr(), &SER_MOD, e1, Some(drop_mod_env)), OK);
            assert_eq!(sqlite3_create_module_v2(db, c"s".as_ptr(), &SER_MOD, e2, Some(drop_mod_env)), OK);
            let after_replace = log.lock().unwrap().join(",");
            exec_ok(db, "CREATE VIRTUAL TABLE t USING s(3)");
            let r = fmt_rows(query_strs(db, "SELECT count(*) FROM t"));
            assert_eq!(sqlite3_close(db), OK);
            format!("mid={after_replace} | r={r} | end={}", log.lock().unwrap().join(","))
        }

        "mod_v1_create_module_table" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let env = make_env(db, log.clone(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module(db, c"s".as_ptr(), &SER_MOD, env), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING s(5)");
            let r = fmt_rows(query_strs(db, "SELECT sum(value) FROM t"));
            assert_eq!(sqlite3_close(db), OK);
            drop_mod_env(env);
            format!("{r} | {}", log.lock().unwrap().join(","))
        }

        "mod_drop_modules_keep_and_all" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let ea_env = make_env(db, log.clone(), Default::default(), MemOpts::default(), Some("drop_a"));
            let eb_env = make_env(db, log.clone(), Default::default(), MemOpts::default(), Some("drop_b"));
            let ec_env = make_env(db, log.clone(), Default::default(), MemOpts::default(), Some("drop_c"));
            assert_eq!(sqlite3_create_module_v2(db, c"ma".as_ptr(), &SER_MOD, ea_env, Some(drop_mod_env)), OK);
            assert_eq!(sqlite3_create_module_v2(db, c"mb".as_ptr(), &SER_MOD, eb_env, Some(drop_mod_env)), OK);
            assert_eq!(sqlite3_create_module_v2(db, c"mc".as_ptr(), &SER_MOD, ec_env, Some(drop_mod_env)), OK);
            let keep = [c"mb".as_ptr(), null()];
            assert_eq!(sqlite3_drop_modules(db, keep.as_ptr().cast_mut()), OK);
            let mut mid: Vec<String> = log.lock().unwrap().clone();
            mid.sort();
            let ea = exec_res(db, "CREATE VIRTUAL TABLE ta USING ma(1)").is_err();
            let eb = exec_res(db, "CREATE VIRTUAL TABLE tb USING mb(3)").is_ok();
            let r = fmt_rows(query_strs(db, "SELECT sum(value) FROM tb"));
            assert_eq!(sqlite3_drop_modules(db, null_mut()), OK);
            assert_eq!(sqlite3_close(db), OK);
            let mut end: Vec<String> = log.lock().unwrap().clone();
            end.sort();
            format!("mid={} ea={ea} eb={eb} r={r} end={}", mid.join(","), end.join(","))
        }

        "mod_eponymous_only" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let env = make_env(db, log.clone(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"epo".as_ptr(), &SER_MOD_EPO, env, Some(drop_mod_env)), OK);
            let r1 = fmt_rows(query_strs(db, "SELECT value FROM epo(3) ORDER BY value"));
            let r2 = exec_res(db, "CREATE VIRTUAL TABLE bad USING epo(3)");
            assert_eq!(sqlite3_close(db), OK);
            format!("q={r1} | c={r2:?} | {}", log.lock().unwrap().join(","))
        }

        "mod_xcreate_args_and_errors" => {
            unsafe extern "C" fn xc(
                db: *mut sqlite3,
                p_aux: *mut c_void,
                argc: c_int,
                argv: *const *const c_char,
                pp_vtab: *mut *mut sqlite3_vtab,
                pz_err: *mut *mut c_char,
            ) -> c_int {
                let env = &*p_aux.cast::<ModEnv>();
                let mut strs = Vec::new();
                for i in 0..argc as usize {
                    strs.push(cstr_opt(*argv.add(i)).unwrap_or_else(|| "NONE".into()));
                }
                env.log.lock().unwrap().push(strs.join("|"));
                if argc > 3 {
                    let a3 = cstr_opt(*argv.add(3));
                    if a3.as_deref() == Some("bad_msg") {
                        *pz_err = alloc_cstr("custom create error");
                        return SQLITE_ERROR;
                    }
                    if a3.as_deref() == Some("bad_nomsg") {
                        return SQLITE_CONSTRAINT;
                    }
                }
                sqlite3_declare_vtab(db, c"CREATE TABLE x(value INTEGER)".as_ptr());
                *pp_vtab = alloc_vtab(p_aux.cast(), 0);
                OK
            }
            let mut m = SER_MOD;
            m.xCreate = Some(xc);
            m.xConnect = Some(xc);
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let env = make_env(db, log.clone(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"argmod".as_ptr(), &m, env, Some(drop_mod_env)), OK);
            let e1 = exec_res(db, "CREATE VIRTUAL TABLE t1 USING argmod(bad_msg)");
            let e2 = exec_res(db, "CREATE VIRTUAL TABLE t2 USING argmod(bad_nomsg)");
            let ok = exec_res(db, "CREATE VIRTUAL TABLE temp.t3 USING argmod(alpha, 'beta')");
            assert_eq!(sqlite3_close(db), OK);
            format!("e1={e1:?} e2={e2:?} ok={ok:?} seen={}", log.lock().unwrap().join(";"))
        }

        "mod_xconnect_reuse_and_err" => {
            unsafe extern "C" fn xconn(
                _db: *mut sqlite3,
                p_aux: *mut c_void,
                _argc: c_int,
                _argv: *const *const c_char,
                _pp_vtab: *mut *mut sqlite3_vtab,
                pz_err: *mut *mut c_char,
            ) -> c_int {
                let env = &*p_aux.cast::<ModEnv>();
                env.log.lock().unwrap().push("xConnect_called".into());
                *pz_err = alloc_cstr("connect boom");
                SQLITE_ERROR
            }
            let mut m = SER_MOD;
            m.xConnect = Some(xconn);
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let env = make_env(db, log.clone(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"cm".as_ptr(), &m, env, Some(drop_mod_env)), OK);
            let r1 = fmt_rows(query_strs(db, "SELECT * FROM cm(2)"));
            exec_ok(db, "CREATE VIRTUAL TABLE t USING cm(2)");
            assert_eq!(sqlite3_close(db), OK);
            format!("epo={r1} | {}", log.lock().unwrap().join(","))
        }

        "mod_declare_vtab_errors" => {
            unsafe extern "C" fn xc(
                db: *mut sqlite3,
                _p_aux: *mut c_void,
                _argc: c_int,
                _argv: *const *const c_char,
                _pp_vtab: *mut *mut sqlite3_vtab,
                pz_err: *mut *mut c_char,
            ) -> c_int {
                let rc = sqlite3_declare_vtab(db, c"NOT VALID SQL".as_ptr());
                if rc != OK {
                    *pz_err = alloc_cstr(&format!("decl:{rc}"));
                    return rc;
                }
                OK
            }
            let db = open_mem();
            let rc_out = sqlite3_declare_vtab(db, c"CREATE TABLE x(a INT)".as_ptr());
            let outside: Result<(), String> = if rc_out == OK { Ok(()) } else { Err(db_err(db, rc_out)) };
            let mut m = SER_MOD;
            m.xCreate = Some(xc);
            m.xConnect = Some(xc);
            let env = make_env(db, Default::default(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"baddecl".as_ptr(), &m, env, Some(drop_mod_env)), OK);
            let inside = exec_res(db, "CREATE VIRTUAL TABLE t USING baddecl");
            assert_eq!(sqlite3_close(db), OK);
            format!("out={outside:?} in={inside:?}")
        }

        "bestindex_constraints_and_omit" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            {
                let mut st = store.lock().unwrap();
                st.rows.insert(1, RowData { a: 10, b: "alpha".into() });
                st.rows.insert(2, RowData { a: 20, b: "beta".into() });
                st.rows.insert(3, RowData { a: 10, b: "gamma".into() });
            }
            unsafe extern "C" fn xf_omit(
                cur: *mut sqlite3_vtab_cursor,
                idx: c_int,
                s: *const c_char,
                argc: c_int,
                argv: *mut *mut sqlite3_value,
            ) -> c_int {
                if idx == 99 {
                    return mem_filter(cur, 0, s, 0, null_mut());
                }
                mem_filter(cur, idx, s, argc, argv)
            }
            let mut m = mem_module_raw();
            m.xFilter = Some(xf_omit);
            let env = make_env(db, log.clone(), store, MemOpts { case_tag: "bestindex_constraints_and_omit", ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &m, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let r = fmt_rows(query_strs(db, "SELECT a, b FROM t WHERE a = 10 AND b != 'beta' ORDER BY b"));
            assert_eq!(sqlite3_close(db), OK);
            format!("r={r} | seen={}", log.lock().unwrap().join(";"))
        }

        "bestindex_idxnum_and_idxstr_free" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(1, RowData { a: 7, b: "ok".into() });
            let env = make_env(db, log.clone(), store, MemOpts { case_tag: "bestindex_idxnum_and_idxstr_free", ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let r = fmt_rows(query_strs(db, "SELECT a, b FROM t"));
            assert_eq!(sqlite3_close(db), OK);
            format!("r={r} | seen={}", log.lock().unwrap().join(","))
        }

        "bestindex_orderby_consumed" | "bestindex_orderby_not_consumed" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            {
                let mut st = store.lock().unwrap();
                st.rows.insert(1, RowData { a: 30, b: "c".into() });
                st.rows.insert(2, RowData { a: 10, b: "a".into() });
                st.rows.insert(3, RowData { a: 20, b: "b".into() });
            }
            let tag = if case == "bestindex_orderby_consumed" { "bestindex_orderby_consumed" } else { "bestindex_orderby_not_consumed" };
            let env = make_env(db, log.clone(), store, MemOpts { case_tag: tag, ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let r = fmt_rows(query_strs(db, "SELECT a, b FROM t ORDER BY a ASC, b DESC"));
            assert_eq!(sqlite3_close(db), OK);
            format!("r={r} | ob={}", log.lock().unwrap().join(","))
        }

        "bestindex_colused_bitmask_70_cols" => {
            unsafe extern "C" fn xc70(
                db: *mut sqlite3,
                p_aux: *mut c_void,
                _argc: c_int,
                _argv: *const *const c_char,
                pp_vtab: *mut *mut sqlite3_vtab,
                _pz_err: *mut *mut c_char,
            ) -> c_int {
                let cols_sql: String = (0..70).map(|i| format!("c{i} INT")).collect::<Vec<_>>().join(",");
                let decl = CString::new(format!("CREATE TABLE x({cols_sql})")).unwrap();
                sqlite3_declare_vtab(db, decl.as_ptr());
                *pp_vtab = alloc_vtab(p_aux.cast(), 0);
                OK
            }
            unsafe extern "C" fn bi70(vt: *mut sqlite3_vtab, info: *mut sqlite3_index_info) -> c_int {
                let mv = &*vt.cast::<MyVTab>();
                let cu = (*info).colUsed;
                (*mv.env).log.lock().unwrap().push(format!("{cu:#x}"));
                OK
            }
            unsafe extern "C" fn eof70(_cur: *mut sqlite3_vtab_cursor) -> c_int { 1 }
            unsafe extern "C" fn xf70(_cur: *mut sqlite3_vtab_cursor, _i: c_int, _s: *const c_char, _a: c_int, _v: *mut *mut sqlite3_value) -> c_int { OK }
            unsafe extern "C" fn disc70(vt: *mut sqlite3_vtab) -> c_int { free_vtab(vt) }
            let mut m = SER_MOD;
            m.xCreate = Some(xc70);
            m.xConnect = Some(xc70);
            m.xBestIndex = Some(bi70);
            m.xFilter = Some(xf70);
            m.xEof = Some(eof70);
            m.xDisconnect = Some(disc70);
            m.xDestroy = Some(disc70);
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let env = make_env(db, log.clone(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"w".as_ptr(), &m, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING w");
            exec_ok(db, "SELECT c0, c5, c62 FROM t");
            exec_ok(db, "SELECT c63 FROM t");
            exec_ok(db, "SELECT c69 FROM t");
            exec_ok(db, "SELECT count(*) FROM t");
            assert_eq!(sqlite3_close(db), OK);
            let x = log.lock().unwrap().join(",");
            x
        }

        "bestindex_idxflags_scan_unique" => {
            let db = open_mem();
            let store = Arc::new(Mutex::new(MemStore::default()));
            {
                let mut st = store.lock().unwrap();
                st.rows.insert(1, RowData { a: 1, b: "one".into() });
                st.rows.insert(2, RowData { a: 2, b: "two".into() });
            }
            let env = make_env(db, Default::default(), store, MemOpts { omit_eq_a: true, case_tag: "bestindex_idxflags_scan_unique", ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let r = fmt_rows(query_strs(db, "SELECT a, b FROM t WHERE a = 2"));
            let eqp = fmt_rows(query_strs(db, "EXPLAIN QUERY PLAN SELECT a, b FROM t WHERE a = 2"));
            assert_eq!(sqlite3_close(db), OK);
            format!("r={r} | eqp={eqp}")
        }

        "bestindex_vtab_in_all_at_once" | "bestindex_vtab_in_null_and_empty" | "bestindex_vtab_in_disabled_with_zero" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            {
                let mut st = store.lock().unwrap();
                for k in [5, 10, 15, 20, 30] {
                    st.rows.insert(k, RowData { a: k, b: format!("v{k}") });
                }
            }
            let tag = match case {
                "bestindex_vtab_in_all_at_once" => "bestindex_vtab_in_all_at_once",
                "bestindex_vtab_in_null_and_empty" => "bestindex_vtab_in_null_and_empty",
                _ => "bestindex_vtab_in_disabled_with_zero",
            };
            let env = make_env(db, log.clone(), store, MemOpts { case_tag: tag, ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let sql = match case {
                "bestindex_vtab_in_all_at_once" => "SELECT a, b FROM t WHERE a IN (30, 10, 20, 10) ORDER BY a",
                "bestindex_vtab_in_null_and_empty" => "SELECT a FROM t WHERE a IN (5, NULL, 15) ORDER BY a",
                _ => "SELECT a, b FROM t WHERE a IN (30, 10) ORDER BY a",
            };
            let r1 = fmt_rows(query_strs(db, sql));
            let r2 = if case == "bestindex_vtab_in_null_and_empty" {
                fmt_rows(query_strs(db, "SELECT a FROM t WHERE a IN ()"))
            } else {
                String::new()
            };
            assert_eq!(sqlite3_close(db), OK);
            format!("r1={r1} r2={r2} | log={}", log.lock().unwrap().join(","))
        }

        "bestindex_vtab_in_error_non_in" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let env = make_env(db, log.clone(), Default::default(), MemOpts { omit_eq_a: true, case_tag: "bestindex_vtab_in_error_non_in", ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(db, "SELECT * FROM t WHERE a = 10");
            assert_eq!(sqlite3_close(db), OK);
            let x = log.lock().unwrap().join(",");
            x
        }

        "bestindex_vtab_rhs_value_literals" | "bestindex_vtab_rhs_value_unavailable" => {
            unsafe extern "C" fn xcrhs(
                db: *mut sqlite3,
                p_aux: *mut c_void,
                _argc: c_int,
                _argv: *const *const c_char,
                pp_vtab: *mut *mut sqlite3_vtab,
                _pz_err: *mut *mut c_char,
            ) -> c_int {
                sqlite3_declare_vtab(db, c"CREATE TABLE x(a INT, b TEXT, c REAL)".as_ptr());
                *pp_vtab = alloc_vtab(p_aux.cast(), 0);
                OK
            }
            unsafe extern "C" fn birhs(vt: *mut sqlite3_vtab, info: *mut sqlite3_index_info) -> c_int {
                let mv = &*vt.cast::<MyVTab>();
                let info_r = &*info;
                let mut out = Vec::new();
                for i in 0..info_r.nConstraint {
                    let c = &*info_r.aConstraint.add(i as usize);
                    let col = c.iColumn;
                    let mut val: *mut sqlite3_value = null_mut();
                    let rc = sqlite3_vtab_rhs_value(info, i, &mut val);
                    let desc = if rc == SQLITE_NOTFOUND {
                        "NOTFOUND".to_string()
                    } else if rc == SQLITE_OK {
                        match sqlite3_value_type(val) {
                            SQLITE_INTEGER => format!("I:{}", sqlite3_value_int64(val)),
                            SQLITE_FLOAT => format!("F:{:.2}", sqlite3_value_double(val)),
                            SQLITE_TEXT => format!("T:{}", cstr_opt(sqlite3_value_text(val).cast()).unwrap_or_default()),
                            SQLITE_NULL => "NULL".to_string(),
                            t => format!("TY:{t}"),
                        }
                    } else {
                        format!("ERR:{rc}")
                    };
                    out.push(format!("{col}={desc}"));
                }
                out.sort();
                (*mv.env).log.lock().unwrap().push(out.join(","));
                OK
            }
            unsafe extern "C" fn eof_empty(_cur: *mut sqlite3_vtab_cursor) -> c_int { 1 }
            unsafe extern "C" fn xf_empty(_cur: *mut sqlite3_vtab_cursor, _i: c_int, _s: *const c_char, _a: c_int, _v: *mut *mut sqlite3_value) -> c_int { OK }
            unsafe extern "C" fn disc_rhs(vt: *mut sqlite3_vtab) -> c_int { free_vtab(vt) }
            let mut m = SER_MOD;
            m.xCreate = Some(xcrhs);
            m.xConnect = Some(xcrhs);
            m.xBestIndex = Some(birhs);
            m.xFilter = Some(xf_empty);
            m.xEof = Some(eof_empty);
            m.xDisconnect = Some(disc_rhs);
            m.xDestroy = Some(disc_rhs);
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let env = make_env(db, log.clone(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &m, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            if case == "bestindex_vtab_rhs_value_literals" {
                exec_ok(db, "SELECT * FROM t WHERE a = 123 AND b = 'hello' AND c = 3.25");
            } else {
                let mut st = null_mut();
                assert_eq!(sqlite3_prepare_v2(db, c"SELECT * FROM t WHERE a = ?1 AND b IS NULL AND c = a + 1".as_ptr(), -1, &mut st, null_mut()), OK);
                assert_eq!(sqlite3_bind_int64(st, 1, 77), OK);
                while sqlite3_step(st) == SQLITE_ROW {}
                assert_eq!(sqlite3_finalize(st), OK);
            }
            assert_eq!(sqlite3_close(db), OK);
            let x = log.lock().unwrap().join(";");
            x
        }

        "bestindex_vtab_distinct_modes" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            for (k, a, b) in [(1, 1, "x"), (2, 1, "y"), (3, 2, "z")] {
                store.lock().unwrap().rows.insert(k, RowData { a, b: b.into() });
            }
            let env = make_env(db, log.clone(), store, MemOpts { case_tag: "bestindex_vtab_distinct_modes", ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let r0 = fmt_rows(query_strs(db, "SELECT a FROM t WHERE b = 'x'"));
            let r1 = fmt_rows(query_strs(db, "SELECT a FROM t GROUP BY a ORDER BY a"));
            let r2 = fmt_rows(query_strs(db, "SELECT DISTINCT a FROM t"));
            let r3 = fmt_rows(query_strs(db, "SELECT DISTINCT a FROM t ORDER BY a"));
            assert_eq!(sqlite3_close(db), OK);
            format!("d={} | r={r0}/{r1}/{r2}/{r3}", log.lock().unwrap().join(","))
        }

        "bestindex_vtab_collation_builtins_and_custom" => {
            unsafe extern "C" fn rev_cmp(_p: *mut c_void, na: c_int, pa: *const c_void, nb: c_int, pb: *const c_void) -> c_int {
                let a = std::slice::from_raw_parts(pa.cast::<u8>(), na as usize);
                let b = std::slice::from_raw_parts(pb.cast::<u8>(), nb as usize);
                match b.cmp(a) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                }
            }
            let db = open_mem();
            assert_eq!(sqlite3_create_collation_v2(db, c"REV".as_ptr(), SQLITE_UTF8, null_mut(), Some(rev_cmp), None), OK);
            let log = Arc::new(Mutex::new(Vec::new()));
            let env = make_env(db, log.clone(), Default::default(), MemOpts { case_tag: "bestindex_vtab_collation_builtins_and_custom", ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(db, "SELECT * FROM t WHERE b = 'a'");
            exec_ok(db, "SELECT * FROM t WHERE b = 'a' COLLATE NOCASE");
            exec_ok(db, "SELECT * FROM t WHERE b = 'a' COLLATE RTRIM");
            exec_ok(db, "SELECT * FROM t WHERE b = 'a' COLLATE REV");
            assert_eq!(sqlite3_close(db), OK);
            let x = log.lock().unwrap().join(";");
            x
        }

        "bestindex_constraint_retry_and_err" => {
            let db = open_mem();
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(1, RowData { a: 5, b: "five".into() });
            let env = make_env(db, Default::default(), store, MemOpts { case_tag: "bestindex_constraint_retry_and_err", ..Default::default() }, None);
            let calls = (*env.cast::<ModEnv>()).calls.clone();
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let r1 = fmt_rows(query_strs(db, "SELECT a FROM t WHERE a = 5"));
            let r2 = exec_res(db, "SELECT a FROM t WHERE a = 999");
            assert_eq!(sqlite3_close(db), OK);
            format!("r1={r1} r2={r2:?} calls={}", *calls.lock().unwrap())
        }

        "bestindex_limit_offset_and_pattern_ops" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            for k in 1..=5 {
                store.lock().unwrap().rows.insert(k, RowData { a: k, b: format!("item_{k}") });
            }
            let env = make_env(db, log.clone(), store, MemOpts { case_tag: "bestindex_limit_offset_and_pattern_ops", ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let r1 = fmt_rows(query_strs(db, "SELECT a FROM t WHERE b LIKE 'item%' LIMIT 2 OFFSET 1"));
            let r2 = fmt_rows(query_strs(db, "SELECT a FROM t WHERE b GLOB 'item_[23]'"));
            let r3 = fmt_rows(query_strs(db, "SELECT a FROM t WHERE b MATCH 'item'"));
            assert_eq!(sqlite3_close(db), OK);
            format!("r1={r1} r2={r2} r3={r3} | ops={}", log.lock().unwrap().join(";"))
        }

        "xfilter_error_and_zerrmsg" => {
            let db = open_mem();
            let env = make_env(db, Default::default(), Default::default(), MemOpts { case_tag: "xfilter_error_and_zerrmsg", ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let r = exec_res(db, "SELECT * FROM t");
            assert_eq!(sqlite3_close(db), OK);
            format!("{r:?}")
        }

        "xnext_and_xcolumn_errors" => {
            let db = open_mem();
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(1, RowData { a: 1, b: "one".into() });
            store.lock().unwrap().rows.insert(2, RowData { a: 2, b: "two".into() });
            let env = make_env(db, Default::default(), store, MemOpts { case_tag: "xnext_and_xcolumn_errors", ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let r1 = exec_res(db, "SELECT b FROM t");
            let r2 = exec_res(db, "SELECT a FROM t");
            assert_eq!(sqlite3_close(db), OK);
            format!("col={r1:?} next={r2:?}")
        }

        "xcolumn_all_types_and_zeroblob" => {
            unsafe extern "C" fn xct(
                db: *mut sqlite3,
                p_aux: *mut c_void,
                _argc: c_int,
                _argv: *const *const c_char,
                pp_vtab: *mut *mut sqlite3_vtab,
                _pz_err: *mut *mut c_char,
            ) -> c_int {
                sqlite3_declare_vtab(db, c"CREATE TABLE x(c_null, c_int, c_real, c_text, c_blob, c_zblob)".as_ptr());
                *pp_vtab = alloc_vtab(p_aux.cast(), 0);
                OK
            }
            unsafe extern "C" fn xft(cur: *mut sqlite3_vtab_cursor, _i: c_int, _s: *const c_char, _a: c_int, _v: *mut *mut sqlite3_value) -> c_int {
                (*cur.cast::<MyCursor>()).series_i = 0;
                OK
            }
            unsafe extern "C" fn xnt(cur: *mut sqlite3_vtab_cursor) -> c_int {
                (*cur.cast::<MyCursor>()).series_i += 1;
                OK
            }
            unsafe extern "C" fn xeoft(cur: *mut sqlite3_vtab_cursor) -> c_int {
                ((*cur.cast::<MyCursor>()).series_i >= 1) as c_int
            }
            unsafe extern "C" fn xcolt(_cur: *mut sqlite3_vtab_cursor, ctx: *mut sqlite3_context, col: c_int) -> c_int {
                match col {
                    0 => sqlite3_result_null(ctx),
                    1 => sqlite3_result_int64(ctx, -9876543210123),
                    2 => sqlite3_result_double(ctx, 12.5),
                    3 => sqlite3_result_text(ctx, c"hello".as_ptr(), 5, SQLITE_STATIC()),
                    4 => {
                        static B: [u8; 4] = [0xde, 0xad, 0xbe, 0xef];
                        sqlite3_result_blob(ctx, B.as_ptr().cast(), 4, SQLITE_STATIC());
                    }
                    _ => {
                        sqlite3_result_zeroblob64(ctx, 6);
                    }
                }
                OK
            }
            unsafe extern "C" fn xridt(_cur: *mut sqlite3_vtab_cursor, rid: *mut sqlite3_int64) -> c_int { *rid = 1; OK }
            unsafe extern "C" fn disct(vt: *mut sqlite3_vtab) -> c_int { free_vtab(vt) }
            let mut m = SER_MOD;
            m.xCreate = Some(xct);
            m.xConnect = Some(xct);
            m.xFilter = Some(xft);
            m.xNext = Some(xnt);
            m.xEof = Some(xeoft);
            m.xColumn = Some(xcolt);
            m.xRowid = Some(xridt);
            m.xDisconnect = Some(disct);
            m.xDestroy = Some(disct);
            let db = open_mem();
            let env = make_env(db, Default::default(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &m, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let r = fmt_rows(query_strs(
                db,
                "SELECT typeof(c_null), typeof(c_int), c_int, typeof(c_real), c_real, c_text, hex(c_blob), length(c_zblob), hex(c_zblob) FROM t",
            ));
            assert_eq!(sqlite3_close(db), OK);
            r
        }

        "xrowid_negative_and_64bit" => {
            let db = open_mem();
            let store = Arc::new(Mutex::new(MemStore::default()));
            {
                let mut st = store.lock().unwrap();
                st.rows.insert(i64::MIN, RowData { a: 1, b: "min".into() });
                st.rows.insert(-42, RowData { a: 2, b: "neg".into() });
                st.rows.insert(0, RowData { a: 3, b: "zero".into() });
                st.rows.insert(1i64 << 52, RowData { a: 4, b: "big".into() });
                st.rows.insert(i64::MAX, RowData { a: 5, b: "max".into() });
            }
            let env = make_env(db, Default::default(), store, MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let r = fmt_rows(query_strs(db, "SELECT rowid, a, b FROM t ORDER BY rowid"));
            assert_eq!(sqlite3_close(db), OK);
            r
        }

        "xupdate_insert_auto_and_explicit_rowid" => {
            let db = open_mem();
            let env = make_env(db, Default::default(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(db, "INSERT INTO t(a, b) VALUES (10, 'auto1')");
            let id1 = sqlite3_last_insert_rowid(db);
            exec_ok(db, "INSERT INTO t(rowid, a, b) VALUES (50, 20, 'exp50')");
            let id2 = sqlite3_last_insert_rowid(db);
            exec_ok(db, "INSERT INTO t(a, b) VALUES (30, 'auto51')");
            let id3 = sqlite3_last_insert_rowid(db);
            let r = fmt_rows(query_strs(db, "SELECT rowid, a, b FROM t ORDER BY rowid"));
            assert_eq!(sqlite3_close(db), OK);
            format!("ids={id1},{id2},{id3} | {r}")
        }

        "xupdate_update_nochange_and_rowid_change" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(10, RowData { a: 100, b: "keep_me".into() });
            store.lock().unwrap().rows.insert(20, RowData { a: 200, b: "other".into() });
            let env = make_env(db, log.clone(), store, MemOpts { use_nochange: true, ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(db, "UPDATE t SET a = 101 WHERE rowid = 10");
            exec_ok(db, "UPDATE t SET rowid = 99, a = 102 WHERE rowid = 10");
            let r = fmt_rows(query_strs(db, "SELECT rowid, a, b FROM t ORDER BY rowid"));
            assert_eq!(sqlite3_close(db), OK);
            format!("r={r} | log={}", log.lock().unwrap().join(","))
        }

        "xupdate_delete_and_last_insert_rowid" => {
            let db = open_mem();
            let env = make_env(db, Default::default(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(db, "INSERT INTO t(rowid, a, b) VALUES (7, 1, 'a'), (8, 2, 'b'), (9, 3, 'c')");
            let id1 = sqlite3_last_insert_rowid(db);
            exec_ok(db, "DELETE FROM t WHERE rowid = 8");
            let id2 = sqlite3_last_insert_rowid(db);
            let r = fmt_rows(query_strs(db, "SELECT rowid, a, b FROM t ORDER BY rowid"));
            exec_ok(db, "DELETE FROM t");
            let r2 = fmt_rows(query_strs(db, "SELECT count(*) FROM t"));
            assert_eq!(sqlite3_close(db), OK);
            format!("ids={id1},{id2} | r={r} | after={r2}")
        }

        "xupdate_on_conflict_all_modes" | "xupdate_constraint_support_behavior" => {
            let cs = case == "xupdate_constraint_support_behavior";
            let tag = if cs { "xupdate_constraint_support_behavior" } else { "xupdate_on_conflict_all_modes" };
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let env = make_env(db, log.clone(), Default::default(), MemOpts { constraint_support: cs, case_tag: tag, ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(db, "INSERT INTO t(a, b) VALUES (1, 'first')");
            let e_ign = exec_res(db, "INSERT OR IGNORE INTO t(a, b) VALUES (1, 'ign'), (2, 'two')");
            let e_rep = exec_res(db, "INSERT OR REPLACE INTO t(a, b) VALUES (1, 'rep')");
            let e_fail = exec_res(db, "INSERT OR FAIL INTO t(a, b) VALUES (3, 'three'), (1, 'fail')");
            let e_abort = exec_res(db, "INSERT OR ABORT INTO t(a, b) VALUES (4, 'four'), (1, 'abort')");
            exec_ok(db, "BEGIN");
            exec_ok(db, "INSERT INTO t(a, b) VALUES (5, 'five')");
            let e_rb = exec_res(db, "INSERT OR ROLLBACK INTO t(a, b) VALUES (1, 'rb')");
            let _ = exec_res(db, "ROLLBACK");
            let r = fmt_rows(query_strs(db, "SELECT rowid, a, b FROM t ORDER BY a"));
            assert_eq!(sqlite3_close(db), OK);
            format!(
                "modes={} | ign={e_ign:?} rep={e_rep:?} fail={e_fail:?} abort={e_abort:?} rb={e_rb:?} | r={r}",
                log.lock().unwrap().join(",")
            )
        }

        "xupdate_returning_clause" => {
            let db = open_mem();
            let env = make_env(db, Default::default(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let r1 = fmt_rows(query_strs(db, "INSERT INTO t(a, b) VALUES (10, 'x'), (20, 'y') RETURNING rowid, a, b"));
            let r2 = fmt_rows(query_strs(db, "UPDATE t SET b = 'z' WHERE a = 10 RETURNING rowid, a, b"));
            let r3 = fmt_rows(query_strs(db, "DELETE FROM t WHERE a = 20 RETURNING rowid, a, b"));
            assert_eq!(sqlite3_close(db), OK);
            format!("i={r1} | u={r2} | d={r3}")
        }

        "xupdate_without_rowid_vtab" => {
            struct WrEnv {
                store: Arc<Mutex<BTreeMap<String, i64>>>,
            }
            #[repr(C)]
            struct WrCur {
                base: sqlite3_vtab_cursor,
                rows: *mut Vec<(String, i64)>,
                idx: usize,
                store: *const Mutex<BTreeMap<String, i64>>,
            }
            unsafe extern "C" fn drop_wr(p: *mut c_void) {
                if !p.is_null() {
                    drop(Box::from_raw(p.cast::<WrEnv>()));
                }
            }
            unsafe extern "C" fn xc_wr(
                db: *mut sqlite3,
                p_aux: *mut c_void,
                _argc: c_int,
                _argv: *const *const c_char,
                pp_vtab: *mut *mut sqlite3_vtab,
                _pz_err: *mut *mut c_char,
            ) -> c_int {
                sqlite3_declare_vtab(db, c"CREATE TABLE x(k TEXT PRIMARY KEY, v INT) WITHOUT ROWID".as_ptr());
                *pp_vtab = alloc_vtab(p_aux.cast(), 0);
                OK
            }
            unsafe extern "C" fn bi_wr(_vt: *mut sqlite3_vtab, _info: *mut sqlite3_index_info) -> c_int { OK }
            unsafe extern "C" fn disc_wr(vt: *mut sqlite3_vtab) -> c_int { free_vtab(vt) }
            unsafe extern "C" fn open_wr(vt: *mut sqlite3_vtab, pp_cur: *mut *mut sqlite3_vtab_cursor) -> c_int {
                let mv = &*vt.cast::<MyVTab>();
                let w = &*(mv.env as *const WrEnv);
                let p = sqlite3_malloc64(std::mem::size_of::<WrCur>() as u64).cast::<WrCur>();
                std::ptr::write_bytes(p, 0, 1);
                (*p).rows = Box::into_raw(Box::new(Vec::new()));
                (*p).store = Arc::as_ptr(&w.store);
                *pp_cur = p.cast();
                OK
            }
            unsafe extern "C" fn close_wr(cur: *mut sqlite3_vtab_cursor) -> c_int {
                let wc = cur.cast::<WrCur>();
                drop(Box::from_raw((*wc).rows));
                sqlite3_free(cur.cast());
                OK
            }
            unsafe extern "C" fn xf_wr(cur: *mut sqlite3_vtab_cursor, _i: c_int, _s: *const c_char, _a: c_int, _v: *mut *mut sqlite3_value) -> c_int {
                let wc = &mut *cur.cast::<WrCur>();
                let st = (*wc.store).lock().unwrap();
                *wc.rows = st.iter().map(|(k, &v)| (k.clone(), v)).collect();
                wc.idx = 0;
                OK
            }
            unsafe extern "C" fn next_wr(cur: *mut sqlite3_vtab_cursor) -> c_int { (*cur.cast::<WrCur>()).idx += 1; OK }
            unsafe extern "C" fn eof_wr(cur: *mut sqlite3_vtab_cursor) -> c_int {
                let wc = &*cur.cast::<WrCur>();
                (wc.idx >= (*wc.rows).len()) as c_int
            }
            unsafe extern "C" fn col_wr(cur: *mut sqlite3_vtab_cursor, ctx: *mut sqlite3_context, col: c_int) -> c_int {
                let wc = &*cur.cast::<WrCur>();
                let rows = &*wc.rows;
                let (k, v) = &rows[wc.idx];
                if col == 0 {
                    sqlite3_result_text(ctx, k.as_ptr().cast(), k.len() as c_int, SQLITE_TRANSIENT());
                } else {
                    sqlite3_result_int64(ctx, *v);
                }
                OK
            }
            unsafe extern "C" fn upd_wr(vt: *mut sqlite3_vtab, argc: c_int, argv: *mut *mut sqlite3_value, _rid: *mut sqlite3_int64) -> c_int {
                let mv = &*vt.cast::<MyVTab>();
                let w = &*(mv.env as *const WrEnv);
                let mut st = w.store.lock().unwrap();
                if argc == 1 {
                    let k = cstr_opt(sqlite3_value_text(*argv).cast()).unwrap();
                    st.remove(&k);
                    return OK;
                }
                if sqlite3_value_type(*argv) != SQLITE_NULL {
                    let old_k = cstr_opt(sqlite3_value_text(*argv).cast()).unwrap();
                    st.remove(&old_k);
                }
                let k = cstr_opt(sqlite3_value_text(*argv.add(2)).cast()).unwrap();
                let v = sqlite3_value_int64(*argv.add(3));
                st.insert(k, v);
                OK
            }
            let m = sqlite3_module {
                iVersion: 1,
                xCreate: Some(xc_wr),
                xConnect: Some(xc_wr),
                xBestIndex: Some(bi_wr),
                xDisconnect: Some(disc_wr),
                xDestroy: Some(disc_wr),
                xOpen: Some(open_wr),
                xClose: Some(close_wr),
                xFilter: Some(xf_wr),
                xNext: Some(next_wr),
                xEof: Some(eof_wr),
                xColumn: Some(col_wr),
                xRowid: None,
                xUpdate: Some(upd_wr),
                xBegin: None, xSync: None, xCommit: None, xRollback: None,
                xFindFunction: None, xRename: None, xSavepoint: None, xRelease: None,
                xRollbackTo: None, xShadowName: None, xIntegrity: None,
            };
            let db = open_mem();
            let env = Box::into_raw(Box::new(WrEnv { store: Default::default() })).cast();
            assert_eq!(sqlite3_create_module_v2(db, c"wr".as_ptr(), &m, env, Some(drop_wr)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING wr");
            exec_ok(db, "INSERT INTO t(k, v) VALUES ('a', 1), ('b', 2)");
            exec_ok(db, "UPDATE t SET k = 'c', v = 3 WHERE k = 'a'");
            exec_ok(db, "DELETE FROM t WHERE k = 'b'");
            let r = fmt_rows(query_strs(db, "SELECT k, v FROM t ORDER BY k"));
            let e_rid = exec_res(db, "SELECT rowid FROM t");
            assert_eq!(sqlite3_close(db), OK);
            format!("r={r} | rid={e_rid:?}")
        }

        "vtab_tx_begin_sync_commit_rollback" | "vtab_tx_sync_and_begin_errors" => {
            let err_mode = case == "vtab_tx_sync_and_begin_errors";
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let sync_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let opts = if err_mode {
                MemOpts {
                    fail_sync_flag: Some(sync_flag.clone()),
                    ..Default::default()
                }
            } else {
                MemOpts::default()
            };
            let env = make_env(db, log.clone(), Default::default(), opts, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            if !err_mode {
                exec_ok(db, "BEGIN; SELECT * FROM t; COMMIT;");
                exec_ok(db, "BEGIN; INSERT INTO t(a, b) VALUES (1, 'c'); COMMIT;");
                exec_ok(db, "BEGIN; INSERT INTO t(a, b) VALUES (2, 'r'); ROLLBACK;");
                let r = fmt_rows(query_strs(db, "SELECT a, b FROM t ORDER BY a"));
                assert_eq!(sqlite3_close(db), OK);
                format!("r={r} | log={}", log.lock().unwrap().join(","))
            } else {
                sync_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                let e_sync = exec_res(db, "BEGIN; INSERT INTO t(a, b) VALUES (1, 'fail_sync'); COMMIT;");
                let _ = exec_res(db, "ROLLBACK");
                sync_flag.store(false, std::sync::atomic::Ordering::Relaxed);
                let r1 = fmt_rows(query_strs(db, "SELECT count(*) FROM t"));
                let log2 = Arc::new(Mutex::new(Vec::new()));
                let env2 = make_env(db, log2.clone(), Default::default(), MemOpts { fail_begin: true, ..Default::default() }, None);
                assert_eq!(sqlite3_create_module_v2(db, c"m2".as_ptr(), &MEM_MOD, env2, Some(drop_mod_env)), OK);
                exec_ok(db, "CREATE VIRTUAL TABLE t2 USING m2");
                let e_beg = exec_res(db, "BEGIN; INSERT INTO t2(a, b) VALUES (1, 'x');");
                let _ = exec_res(db, "ROLLBACK");
                assert_eq!(sqlite3_close(db), OK);
                format!("sync={e_sync:?} r1={r1} beg={e_beg:?} log1={} log2={}", log.lock().unwrap().join(","), log2.lock().unwrap().join(","))
            }
        }

        "vtab_savepoints_nested_and_autocommit" | "vtab_savepoint_error_propagation" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let opts = if case == "vtab_savepoint_error_propagation" {
                MemOpts { fail_rollback_to: Some(1), ..Default::default() }
            } else {
                MemOpts::default()
            };
            let env = make_env(db, log.clone(), Default::default(), opts, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            if case == "vtab_savepoints_nested_and_autocommit" {
                exec_ok(db, "BEGIN");
                exec_ok(db, "INSERT INTO t(a, b) VALUES (1, 'base')");
                exec_ok(db, "SAVEPOINT sp1");
                exec_ok(db, "INSERT INTO t(a, b) VALUES (2, 'sp1')");
                exec_ok(db, "SAVEPOINT sp2");
                exec_ok(db, "INSERT INTO t(a, b) VALUES (3, 'sp2')");
                exec_ok(db, "ROLLBACK TO sp2");
                exec_ok(db, "INSERT INTO t(a, b) VALUES (4, 'after_rb2')");
                exec_ok(db, "RELEASE sp2");
                exec_ok(db, "ROLLBACK TO sp1");
                exec_ok(db, "RELEASE sp1");
                exec_ok(db, "COMMIT");
                exec_ok(db, "SAVEPOINT auto_sp; INSERT INTO t(a, b) VALUES (5, 'auto'); ROLLBACK TO auto_sp; RELEASE auto_sp;");
                let r = fmt_rows(query_strs(db, "SELECT a, b FROM t ORDER BY a"));
                assert_eq!(sqlite3_close(db), OK);
                format!("r={r} | log={}", log.lock().unwrap().join(","))
            } else {
                exec_ok(db, "BEGIN");
                exec_ok(db, "INSERT INTO t(a, b) VALUES (1, 'base')");
                exec_ok(db, "SAVEPOINT sp0");
                exec_ok(db, "SAVEPOINT sp1");
                let e = exec_res(db, "ROLLBACK TO sp1");
                exec_ok(db, "ROLLBACK");
                assert_eq!(sqlite3_close(db), OK);
                format!("e={e:?} | log={}", log.lock().unwrap().join(","))
            }
        }

        "vtab_rename_success_and_error" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(1, RowData { a: 7, b: "ren".into() });
            let e1 = make_env(db, log.clone(), store.clone(), MemOpts::default(), None);
            let e2 = make_env(db, log.clone(), store, MemOpts { fail_rename: true, ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m1".as_ptr(), &MEM_MOD, e1, Some(drop_mod_env)), OK);
            assert_eq!(sqlite3_create_module_v2(db, c"m2".as_ptr(), &MEM_MOD, e2, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE vt1 USING m1");
            exec_ok(db, "ALTER TABLE vt1 RENAME TO vt2");
            let r_new = fmt_rows(query_strs(db, "SELECT a, b FROM vt2"));
            let r_old = exec_res(db, "SELECT * FROM vt1");
            exec_ok(db, "CREATE VIRTUAL TABLE vt3 USING m2");
            let e_ren = exec_res(db, "ALTER TABLE vt3 RENAME TO vt4");
            let r_vt3 = fmt_rows(query_strs(db, "SELECT a, b FROM vt3"));
            assert_eq!(sqlite3_close(db), OK);
            format!("new={r_new} old={r_old:?} eren={e_ren:?} vt3={r_vt3} | {}", log.lock().unwrap().join(","))
        }

        "vtab_shadow_name_defensive" => {
            let db = open_mem();
            let env = make_env(db, Default::default(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"sh".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE vt USING sh");
            exec_ok(db, "CREATE TABLE vt_shadow(x INT)");
            exec_ok(db, "CREATE TABLE vt_other(x INT)");
            let mut out: c_int = -1;
            assert_eq!(sqlite3_db_config(db, SQLITE_DBCONFIG_DEFENSIVE, 1 as c_int, &mut out as *mut c_int), OK);
            let e_ins_sh = exec_res(db, "INSERT INTO vt_shadow VALUES (1)");
            let e_drop_sh = exec_res(db, "DROP TABLE vt_shadow");
            let ok_other = exec_res(db, "INSERT INTO vt_other VALUES (2)");
            assert_eq!(sqlite3_db_config(db, SQLITE_DBCONFIG_DEFENSIVE, 0 as c_int, &mut out as *mut c_int), OK);
            let ok_after = exec_res(db, "INSERT INTO vt_shadow VALUES (3)");
            assert_eq!(sqlite3_close(db), OK);
            format!("def_on={out} ins_sh={e_ins_sh:?} drop_sh={e_drop_sh:?} other={ok_other:?} after={ok_after:?}")
        }

        "vtab_integrity_v4_ok_and_corrupt" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let e_ok = make_env(db, log.clone(), Default::default(), MemOpts { integrity_rc: OK, ..Default::default() }, None);
            let e_bad = make_env(db, log.clone(), Default::default(), MemOpts { integrity_err: Some("corrupt vtab row 3"), integrity_rc: OK, ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"mok".as_ptr(), &MEM_MOD, e_ok, Some(drop_mod_env)), OK);
            assert_eq!(sqlite3_create_module_v2(db, c"mbad".as_ptr(), &MEM_MOD, e_bad, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE tok USING mok");
            let ic1 = fmt_rows(query_strs(db, "PRAGMA integrity_check"));
            exec_ok(db, "CREATE VIRTUAL TABLE tbad USING mbad");
            let ic2 = fmt_rows(query_strs(db, "PRAGMA integrity_check"));
            let qc2 = fmt_rows(query_strs(db, "PRAGMA quick_check"));
            assert_eq!(sqlite3_close(db), OK);
            format!("ic1={ic1} | ic2={ic2} | qc2={qc2} | log={}", log.lock().unwrap().join(","))
        }

        "vtab_config_innocuous_directonly_misuse" => {
            let db = open_mem();
            let rc_mis = sqlite3_vtab_config(db, SQLITE_VTAB_INNOCUOUS);
            let misuse: Result<(), i32> = if rc_mis == OK { Ok(()) } else { Err(rc_mis) };
            let e_def = make_env(db, Default::default(), Default::default(), MemOpts::default(), None);
            let e_inn = make_env(db, Default::default(), Default::default(), MemOpts { innocuous: true, ..Default::default() }, None);
            let e_dir = make_env(db, Default::default(), Default::default(), MemOpts { directonly: true, ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"mdef".as_ptr(), &MEM_MOD, e_def, Some(drop_mod_env)), OK);
            assert_eq!(sqlite3_create_module_v2(db, c"minn".as_ptr(), &MEM_MOD, e_inn, Some(drop_mod_env)), OK);
            assert_eq!(sqlite3_create_module_v2(db, c"mdir".as_ptr(), &MEM_MOD, e_dir, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE tdef USING mdef");
            exec_ok(db, "CREATE VIRTUAL TABLE tinn USING minn");
            exec_ok(db, "CREATE VIRTUAL TABLE tdir USING mdir");
            exec_ok(db, "CREATE VIEW vdef AS SELECT a FROM tdef");
            exec_ok(db, "CREATE VIEW vinn AS SELECT a FROM tinn");
            exec_ok(db, "CREATE VIEW vdir AS SELECT a FROM tdir");
            let r_dir_default = exec_res(db, "SELECT * FROM vdir");
            exec_ok(db, "PRAGMA trusted_schema = 0");
            let r_def_untrusted = exec_res(db, "SELECT * FROM vdef");
            let r_inn_untrusted = exec_res(db, "SELECT * FROM vinn");
            assert_eq!(sqlite3_close(db), OK);
            format!("mis={misuse:?} dir={r_dir_default:?} def_u={r_def_untrusted:?} inn_u={r_inn_untrusted:?}")
        }

        "vtab_config_uses_all_schemas" => {
            let db = open_mem();
            let rc_mis = sqlite3_vtab_config(db, SQLITE_VTAB_USES_ALL_SCHEMAS);
            let env = make_env(db, Default::default(), Default::default(), MemOpts { uses_all_schemas: true, ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"ma".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE ta USING ma");
            exec_ok(db, "INSERT INTO ta(a, b) VALUES (1, 'one')");
            exec_ok(db, "ATTACH ':memory:' AS aux; CREATE TABLE aux.u(k INT); INSERT INTO aux.u VALUES (1);");
            let r = fmt_rows(query_strs(db, "SELECT ta.a, ta.b FROM ta JOIN aux.u ON ta.a = u.k"));
            assert_eq!(sqlite3_close(db), OK);
            format!("mis={rc_mis} r={r}")
        }

        "vtab_xdestroy_error_keeps_table" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(1, RowData { a: 42, b: "kept".into() });
            let env = make_env(db, log.clone(), store, MemOpts { fail_destroy: true, ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let e_drop = exec_res(db, "DROP TABLE t");
            let r = fmt_rows(query_strs(db, "SELECT a, b FROM t"));
            assert_eq!(sqlite3_close(db), OK);
            format!("drop={e_drop:?} r={r} log={}", log.lock().unwrap().join(","))
        }

        "vtab_savepoint_and_release_errors" => {
            let db = open_mem();
            let l1 = Arc::new(Mutex::new(Vec::new()));
            let l2 = Arc::new(Mutex::new(Vec::new()));
            let e1 = make_env(db, l1.clone(), Default::default(), MemOpts { fail_savepoint: Some(0), ..Default::default() }, None);
            let e2 = make_env(db, l2.clone(), Default::default(), MemOpts { fail_release: Some(0), ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m1".as_ptr(), &MEM_MOD, e1, Some(drop_mod_env)), OK);
            assert_eq!(sqlite3_create_module_v2(db, c"m2".as_ptr(), &MEM_MOD, e2, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t1 USING m1");
            exec_ok(db, "CREATE VIRTUAL TABLE t2 USING m2");
            exec_ok(db, "BEGIN");
            exec_ok(db, "INSERT INTO t1(a, b) VALUES (1, 'ok')");
            let e_sp = exec_res(db, "SAVEPOINT s0");
            let _ = exec_res(db, "ROLLBACK");
            exec_ok(db, "BEGIN");
            exec_ok(db, "INSERT INTO t2(a, b) VALUES (2, 'ok2')");
            exec_ok(db, "SAVEPOINT r0");
            exec_ok(db, "INSERT INTO t2(a, b) VALUES (3, 'in_sp')");
            let e_rel = exec_res(db, "RELEASE r0");
            let _ = exec_res(db, "ROLLBACK");
            assert_eq!(sqlite3_close(db), OK);
            format!("sp={e_sp:?} rel={e_rel:?} l1={} l2={}", l1.lock().unwrap().join(","), l2.lock().unwrap().join(","))
        }

        "bestindex_idxstr_static_and_argv_order" => {
            unsafe extern "C" fn bi_rev(vt: *mut sqlite3_vtab, info: *mut sqlite3_index_info) -> c_int {
                let _ = vt;
                let ir = &mut *info;
                for i in 0..ir.nConstraint as usize {
                    let c = &*ir.aConstraint.add(i);
                    let u = &mut *ir.aConstraintUsage.add(i);
                    if c.usable != 0 && c.op == SQLITE_INDEX_CONSTRAINT_EQ as u8 {
                        if c.iColumn == 0 {
                            u.argvIndex = 2;
                            u.omit = 1;
                        } else if c.iColumn == 1 {
                            u.argvIndex = 1;
                            u.omit = 1;
                        }
                    }
                }
                ir.idxNum = 77;
                ir.idxStr = c"static_77".as_ptr().cast_mut();
                ir.needToFreeIdxStr = 0;
                OK
            }
            unsafe extern "C" fn xf_rev(cur: *mut sqlite3_vtab_cursor, idx: c_int, s: *const c_char, argc: c_int, argv: *mut *mut sqlite3_value) -> c_int {
                let mc = &mut *cur.cast::<MyCursor>();
                let env = &*(*mc.vtab).env;
                let sn = cstr_opt(s).unwrap_or_default();
                let a0 = if argc > 0 { cstr_opt(sqlite3_value_text(*argv.add(0)).cast()).unwrap_or_default() } else { "-".into() };
                let a1 = if argc > 1 { sqlite3_value_int64(*argv.add(1)) } else { -1 };
                env.log.lock().unwrap().push(format!("{idx}:{sn}:{a0}:{a1}"));
                let st = env.store.lock().unwrap();
                *mc.rows = st.rows.iter().filter(|(_, r)| r.a == a1 && r.b == a0).map(|(&k, r)| (k, r.clone())).collect();
                mc.idx = 0;
                OK
            }
            let mut m = mem_module_raw();
            m.xBestIndex = Some(bi_rev);
            m.xFilter = Some(xf_rev);
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(1, RowData { a: 10, b: "ten".into() });
            store.lock().unwrap().rows.insert(2, RowData { a: 20, b: "twenty".into() });
            let env = make_env(db, log.clone(), store, MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &m, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            let mut st = null_mut();
            assert_eq!(sqlite3_prepare_v2(db, c"SELECT a, b FROM t WHERE a = ?1 AND b = ?2".as_ptr(), -1, &mut st, null_mut()), OK);
            assert_eq!(sqlite3_bind_int64(st, 1, 10), OK);
            assert_eq!(sqlite3_bind_text(st, 2, c"ten".as_ptr(), 3, SQLITE_STATIC()), OK);
            let mut rows1 = Vec::new();
            while sqlite3_step(st) == SQLITE_ROW {
                rows1.push(format!("{}|{}", sqlite3_column_int64(st, 0), cstr_opt(sqlite3_column_text(st, 1).cast()).unwrap()));
            }
            assert_eq!(sqlite3_reset(st), OK);
            assert_eq!(sqlite3_bind_int64(st, 1, 20), OK);
            assert_eq!(sqlite3_bind_text(st, 2, c"twenty".as_ptr(), 6, SQLITE_STATIC()), OK);
            let mut rows2 = Vec::new();
            while sqlite3_step(st) == SQLITE_ROW {
                rows2.push(format!("{}|{}", sqlite3_column_int64(st, 0), cstr_opt(sqlite3_column_text(st, 1).cast()).unwrap()));
            }
            assert_eq!(sqlite3_finalize(st), OK);
            assert_eq!(sqlite3_close(db), OK);
            format!("r1={} r2={} log={}", rows1.join(";"), rows2.join(";"), log.lock().unwrap().join(","))
        }

        "vtab_hidden_columns_and_declare" => {
            unsafe extern "C" fn xc_h(db: *mut sqlite3, p_aux: *mut c_void, _a: c_int, _v: *const *const c_char, pp: *mut *mut sqlite3_vtab, _e: *mut *mut c_char) -> c_int {
                sqlite3_declare_vtab(db, c"CREATE TABLE x(a INT, h INT HIDDEN, b TEXT)".as_ptr());
                *pp = alloc_vtab(p_aux.cast(), 0);
                OK
            }
            unsafe extern "C" fn xcol_h(cur: *mut sqlite3_vtab_cursor, ctx: *mut sqlite3_context, col: c_int) -> c_int {
                let mc = &*cur.cast::<MyCursor>();
                let rows = &*mc.rows;
                let row = &rows[mc.idx].1;
                match col {
                    0 => sqlite3_result_int64(ctx, row.a),
                    1 => sqlite3_result_int64(ctx, row.a * 10),
                    _ => sqlite3_result_text(ctx, row.b.as_ptr().cast(), row.b.len() as c_int, SQLITE_TRANSIENT()),
                }
                OK
            }
            unsafe extern "C" fn xupd_h(vt: *mut sqlite3_vtab, argc: c_int, argv: *mut *mut sqlite3_value, p_rowid: *mut sqlite3_int64) -> c_int {
                let mv = &*vt.cast::<MyVTab>();
                let env = &*mv.env;
                if argc == 1 {
                    return OK;
                }
                let a = sqlite3_value_int64(*argv.add(2));
                let h = if sqlite3_value_type(*argv.add(3)) == SQLITE_NULL { -1 } else { sqlite3_value_int64(*argv.add(3)) };
                let b = cstr_opt(sqlite3_value_text(*argv.add(4)).cast()).unwrap_or_default();
                env.log.lock().unwrap().push(format!("ins:{a}:{h}:{b}"));
                let mut st = env.store.lock().unwrap();
                st.next_id += 1;
                let id = st.next_id;
                st.rows.insert(id, RowData { a, b });
                *p_rowid = id;
                OK
            }
            let mut m = mem_module_raw();
            m.xCreate = Some(xc_h);
            m.xConnect = Some(xc_h);
            m.xColumn = Some(xcol_h);
            m.xUpdate = Some(xupd_h);
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let env = make_env(db, log.clone(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"mh".as_ptr(), &m, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE th USING mh");
            exec_ok(db, "INSERT INTO th VALUES (1, 'v1')");
            exec_ok(db, "INSERT INTO th(a, h, b) VALUES (2, 99, 'v2')");
            let star = fmt_rows(query_strs(db, "SELECT * FROM th ORDER BY a"));
            let all = fmt_rows(query_strs(db, "SELECT a, h, b FROM th ORDER BY a"));
            assert_eq!(sqlite3_close(db), OK);
            format!("star={star} | all={all} | log={}", log.lock().unwrap().join(","))
        }

        "vtab_xintegrity_error_rc" => {
            let db = open_mem();
            let log = Arc::new(Mutex::new(Vec::new()));
            let e1 = make_env(db, log.clone(), Default::default(), MemOpts { integrity_rc: SQLITE_CORRUPT, integrity_err: Some("bad magic"), ..Default::default() }, None);
            let e2 = make_env(db, log.clone(), Default::default(), MemOpts { integrity_rc: SQLITE_CORRUPT, integrity_err: None, ..Default::default() }, None);
            assert_eq!(sqlite3_create_module_v2(db, c"m1".as_ptr(), &MEM_MOD, e1, Some(drop_mod_env)), OK);
            assert_eq!(sqlite3_create_module_v2(db, c"m2".as_ptr(), &MEM_MOD, e2, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t1 USING m1");
            let r1 = fmt_rows(query_strs(db, "PRAGMA integrity_check"));
            exec_ok(db, "CREATE VIRTUAL TABLE t2 USING m2");
            let r2 = fmt_rows(query_strs(db, "PRAGMA integrity_check"));
            assert_eq!(sqlite3_close(db), OK);
            format!("r1={r1} | r2={r2} | log={}", log.lock().unwrap().join(","))
        }

        "vtab_joins_cte_subquery_and_reentrant" => {
            let db = open_mem();
            let env = make_env(db, Default::default(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"m".as_ptr(), &MEM_MOD, env, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(db, "INSERT INTO t(a, b) VALUES (1, 'one'), (2, 'two'), (3, 'three')");
            let r1 = fmt_rows(query_strs(
                db,
                "WITH cte AS (SELECT a, b FROM t WHERE a >= 2) SELECT c1.a, c2.b FROM cte c1 JOIN t c2 ON c1.a = c2.a ORDER BY c1.a",
            ));

            unsafe extern "C" fn xc_r(
                db: *mut sqlite3,
                p_aux: *mut c_void,
                _argc: c_int,
                _argv: *const *const c_char,
                pp_vtab: *mut *mut sqlite3_vtab,
                _pz_err: *mut *mut c_char,
            ) -> c_int {
                sqlite3_declare_vtab(db, c"CREATE TABLE x(k INT)".as_ptr());
                exec_ok(db, "CREATE TABLE IF NOT EXISTS _backing(k INT)");
                exec_ok(db, "INSERT INTO _backing VALUES (10), (20)");
                *pp_vtab = alloc_vtab(p_aux.cast(), 0);
                OK
            }
            unsafe extern "C" fn xf_r(
                cur: *mut sqlite3_vtab_cursor,
                _i: c_int,
                _s: *const c_char,
                _a: c_int,
                _v: *mut *mut sqlite3_value,
            ) -> c_int {
                let mc = &mut *cur.cast::<MyCursor>();
                let env = &*(*mc.vtab).env;
                let rows = query_strs(env.db, "SELECT k FROM _backing ORDER BY k").unwrap();
                *mc.rows = rows.into_iter().map(|r| (r[0].parse().unwrap(), RowData { a: 0, b: String::new() })).collect();
                mc.idx = 0;
                OK
            }
            unsafe extern "C" fn xcol_r(cur: *mut sqlite3_vtab_cursor, ctx: *mut sqlite3_context, _col: c_int) -> c_int {
                let mc = &*cur.cast::<MyCursor>();
                let rows = &*mc.rows;
                sqlite3_result_int64(ctx, rows[mc.idx].0);
                OK
            }
            unsafe extern "C" fn xrid_r(cur: *mut sqlite3_vtab_cursor, rid: *mut sqlite3_int64) -> c_int {
                let mc = &*cur.cast::<MyCursor>();
                let rows = &*mc.rows;
                *rid = rows[mc.idx].0;
                OK
            }
            unsafe extern "C" fn xeof_r(cur: *mut sqlite3_vtab_cursor) -> c_int {
                let mc = &*cur.cast::<MyCursor>();
                (mc.idx >= (*mc.rows).len()) as c_int
            }
            unsafe extern "C" fn xnext_r(cur: *mut sqlite3_vtab_cursor) -> c_int {
                (*cur.cast::<MyCursor>()).idx += 1;
                OK
            }
            unsafe extern "C" fn xdisc_r(vt: *mut sqlite3_vtab) -> c_int { free_vtab(vt) }
            let mut mr = mem_module_raw();
            mr.iVersion = 1;
            mr.xCreate = Some(xc_r);
            mr.xConnect = Some(xc_r);
            mr.xFilter = Some(xf_r);
            mr.xNext = Some(xnext_r);
            mr.xEof = Some(xeof_r);
            mr.xColumn = Some(xcol_r);
            mr.xRowid = Some(xrid_r);
            mr.xDisconnect = Some(xdisc_r);
            mr.xDestroy = Some(xdisc_r);
            mr.xUpdate = None;
            mr.xBegin = None;
            mr.xSync = None;
            mr.xCommit = None;
            mr.xRollback = None;
            mr.xRename = None;
            mr.xSavepoint = None;
            mr.xRelease = None;
            mr.xRollbackTo = None;
            mr.xShadowName = None;
            mr.xIntegrity = None;
            let env2 = make_env(db, Default::default(), Default::default(), MemOpts::default(), None);
            assert_eq!(sqlite3_create_module_v2(db, c"mr".as_ptr(), &mr, env2, Some(drop_mod_env)), OK);
            exec_ok(db, "CREATE VIRTUAL TABLE tr USING mr");
            let r2 = fmt_rows(query_strs(db, "SELECT k FROM tr ORDER BY k"));
            assert_eq!(sqlite3_close(db), OK);
            format!("r1={r1} | r2={r2}")
        }

        _ => return None,
    };
    Some(out)
}
