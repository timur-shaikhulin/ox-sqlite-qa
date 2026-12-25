#![allow(dead_code)]
use crate::util::*;
use ox_sqlite::*;
use std::collections::{BTreeMap, HashMap};
use std::ffi::{CStr, CString};
use std::path::Path;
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

struct DropGuard {
    log: Arc<Mutex<Vec<String>>>,
    tag: &'static str,
}
impl Drop for DropGuard {
    fn drop(&mut self) {
        self.log.lock().unwrap().push(self.tag.to_string());
    }
}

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
}

fn mem_module(
    log: Arc<Mutex<Vec<String>>>,
    store: Arc<Mutex<MemStore>>,
    opts: MemOpts,
    guard: Option<Arc<DropGuard>>,
) -> sqlite3_module {
    let cursors: Arc<Mutex<HashMap<Handle<sqlite3_vtab_cursor>, (Vec<(i64, RowData)>, usize)>>> =
        Default::default();

    let connect = {
        let log = log.clone();
        let opts = opts.clone();
        let guard = guard.clone();
        move |l: &mut Library,
              db: Option<Handle<sqlite3>>,
              _args: &[Option<&CStr>],
              vt: &mut Option<Handle<sqlite3_vtab>>,
              _err: &mut Option<CString>|
              -> i32 {
            let _keep = &guard;
            let db = db.unwrap();
            let sch = if opts.schema.is_empty() {
                "CREATE TABLE x(a INTEGER, b TEXT)"
            } else {
                opts.schema
            };
            if let Err(e) = l.sqlite3_declare_vtab(db, sch) {
                return e.code;
            }
            if opts.constraint_support {
                let _ = l.sqlite3_vtab_config(
                    db,
                    VtabConfig::SQLITE_VTAB_CONSTRAINT_SUPPORT,
                    &mut [Arg::Int(1)],
                );
            }
            if opts.innocuous {
                let _ = l.sqlite3_vtab_config(db, VtabConfig::SQLITE_VTAB_INNOCUOUS, &mut []);
            }
            if opts.directonly {
                let _ = l.sqlite3_vtab_config(db, VtabConfig::SQLITE_VTAB_DIRECTONLY, &mut []);
            }
            if opts.uses_all_schemas {
                let _ = l.sqlite3_vtab_config(db, VtabConfig::SQLITE_VTAB_USES_ALL_SCHEMAS, &mut []);
            }
            *vt = l.alloc_record::<sqlite3_vtab>();
            log.lock().unwrap().push("connect".into());
            OK
        }
    };

    sqlite3_module {
        iVersion: 4,
        xCreate: Some(Arc::new(connect.clone())),
        xConnect: Some(Arc::new(connect)),
        xBestIndex: Some(Arc::new({
            let opts = opts.clone();
            move |l: &mut Library, _vt: Option<Handle<sqlite3_vtab>>, info: Option<Handle<sqlite3_index_info>>| -> i32 {
                let info = info.unwrap();
                let (n, cons, usage) = {
                    let v = l.view(info);
                    (v.nConstraint(), v.aConstraint(), v.aConstraintUsage())
                };
                let mut argv_idx = 0;
                for i in 0..n {
                    let c: Handle<sqlite3_index_constraint> = l.element(cons.unwrap(), i as usize);
                    let (col, op, usable) = {
                        let cv = l.view(c);
                        (cv.iColumn(), cv.op(), cv.usable())
                    };
                    if usable != 0 && col == 0 && op == SQLITE_INDEX_CONSTRAINT_EQ as u8 && opts.omit_eq_a {
                        let u: Handle<sqlite3_index_constraint_usage> =
                            l.element(usage.unwrap(), i as usize);
                        argv_idx += 1;
                        l.view_mut(u).set_argvIndex(argv_idx);
                        l.view_mut(u).set_omit(1);
                        l.view_mut(info).set_idxNum(1);
                    }
                }
                l.view_mut(info).set_estimatedCost(10.0);
                l.view_mut(info).set_estimatedRows(10);
                OK
            }
        })),
        xDisconnect: Some(Arc::new({
            let log = log.clone();
            move |l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| {
                log.lock().unwrap().push("disconnect".into());
                l.free_record(vt.unwrap());
                OK
            }
        })),
        xDestroy: Some(Arc::new({
            let log = log.clone();
            move |l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| {
                log.lock().unwrap().push("destroy".into());
                if opts.fail_destroy {
                    let msg = alloc_cstr(l, "destroy refused");
                    l.view_mut(vt.unwrap()).set_zErrMsg(Some(msg));
                    return SQLITE_ERROR;
                }
                l.free_record(vt.unwrap());
                OK
            }
        })),
        xOpen: Some(Arc::new({
            let cursors = cursors.clone();
            move |l: &mut Library, _vt: Option<Handle<sqlite3_vtab>>, cur: &mut Option<Handle<sqlite3_vtab_cursor>>| {
                *cur = l.alloc_record::<sqlite3_vtab_cursor>();
                cursors.lock().unwrap().insert(cur.unwrap(), (Vec::new(), 0));
                OK
            }
        })),
        xClose: Some(Arc::new({
            let cursors = cursors.clone();
            move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                cursors.lock().unwrap().remove(&cur.unwrap());
                l.free_record(cur.unwrap());
                OK
            }
        })),
        xFilter: Some(Arc::new({
            let cursors = cursors.clone();
            let store = store.clone();
            move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, idx: i32, _s: Option<&CStr>, argv: &[Handle<sqlite3_value>]| {
                let st = store.lock().unwrap();
                let mut rows: Vec<(i64, RowData)> = if idx == 1 && !argv.is_empty() {
                    let target = l.sqlite3_value_int64(argv[0]);
                    st.rows
                        .iter()
                        .filter(|(_, r)| r.a == target)
                        .map(|(&k, r)| (k, r.clone()))
                        .collect()
                } else {
                    st.rows.iter().map(|(&k, r)| (k, r.clone())).collect()
                };
                if opts.omit_eq_a && idx == 1 && rows.is_empty() {
                    // keep empty
                }
                let _ = &mut rows;
                *cursors.lock().unwrap().get_mut(&cur.unwrap()).unwrap() = (rows, 0);
                OK
            }
        })),
        xNext: Some(Arc::new({
            let cursors = cursors.clone();
            move |_l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                cursors.lock().unwrap().get_mut(&cur.unwrap()).unwrap().1 += 1;
                OK
            }
        })),
        xEof: Some(Arc::new({
            let cursors = cursors.clone();
            move |_l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                let g = cursors.lock().unwrap();
                let (rows, i) = &g[&cur.unwrap()];
                (*i >= rows.len()) as i32
            }
        })),
        xColumn: Some(Arc::new({
            let cursors = cursors.clone();
            let log = log.clone();
            move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, ctx: Option<Handle<sqlite3_context>>, col: i32| {
                let ctx = ctx.unwrap();
                if opts.use_nochange && col == 1 && l.sqlite3_vtab_nochange(ctx) != 0 {
                    log.lock().unwrap().push("xcol_nochange".into());
                    return OK;
                }
                let row = {
                    let g = cursors.lock().unwrap();
                    let (rows, i) = &g[&cur.unwrap()];
                    rows[*i].1.clone()
                };
                match col {
                    0 => l.sqlite3_result_int64(ctx, row.a),
                    _ => l.sqlite3_result_text(ctx, Some(row.b.as_bytes())),
                }
                OK
            }
        })),
        xRowid: Some(Arc::new({
            let cursors = cursors.clone();
            move |_l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, rowid: &mut i64| {
                let g = cursors.lock().unwrap();
                let (rows, i) = &g[&cur.unwrap()];
                *rowid = rows[*i].0;
                OK
            }
        })),
        xUpdate: Some(Arc::new({
            let store = store.clone();
            let log = log.clone();
            let opts = opts.clone();
            move |l: &mut Library, _vt: Option<Handle<sqlite3_vtab>>, argv: &[Handle<sqlite3_value>], p_rowid: &mut i64| -> i32 {
                let mut st = store.lock().unwrap();
                if argv.len() == 1 {
                    let old_id = l.sqlite3_value_int64(argv[0]);
                    st.rows.remove(&old_id);
                    return OK;
                }
                let old_ty = l.sqlite3_value_type(argv[0]);
                let new_ty = l.sqlite3_value_type(argv[1]);
                let a = l.sqlite3_value_int64(argv[2]);
                let b_nc = if opts.use_nochange { l.sqlite3_value_nochange(argv[3]) } else { 0 };
                let b_str = if b_nc != 0 {
                    log.lock().unwrap().push("xupd_nochange".into());
                    let old_id = l.sqlite3_value_int64(argv[0]);
                    st.rows.get(&old_id).map(|r| r.b.clone()).unwrap_or_default()
                } else {
                    l.sqlite3_value_text(argv[3])
                        .map(|c| c.to_string_lossy().into_owned())
                        .unwrap_or_default()
                };
                if old_ty == Datatype::SQLITE_NULL {
                    let rid = if new_ty == Datatype::SQLITE_NULL {
                        st.next_id += 1;
                        st.next_id
                    } else {
                        let r = l.sqlite3_value_int64(argv[1]);
                        if r > st.next_id {
                            st.next_id = r;
                        }
                        r
                    };
                    st.rows.insert(rid, RowData { a, b: b_str });
                    *p_rowid = rid;
                    OK
                } else {
                    let old_id = l.sqlite3_value_int64(argv[0]);
                    let new_id = if new_ty == Datatype::SQLITE_NULL {
                        old_id
                    } else {
                        l.sqlite3_value_int64(argv[1])
                    };
                    st.rows.remove(&old_id);
                    st.rows.insert(new_id, RowData { a, b: b_str });
                    *p_rowid = new_id;
                    OK
                }
            }
        })),
        xBegin: Some(Arc::new({
            let log = log.clone();
            let store = store.clone();
            move |l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| {
                log.lock().unwrap().push("xBegin".into());
                if opts.fail_begin {
                    let msg = alloc_cstr(l, "begin refused");
                    l.view_mut(vt.unwrap()).set_zErrMsg(Some(msg));
                    return SQLITE_ERROR;
                }
                let mut st = store.lock().unwrap();
                st.snapshot = Some(st.rows.clone());
                OK
            }
        })),
        xSync: Some(Arc::new({
            let log = log.clone();
            let flag = opts.fail_sync_flag.clone();
            move |l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| {
                log.lock().unwrap().push("xSync".into());
                let should_fail = opts.fail_sync
                    || flag
                        .as_ref()
                        .is_some_and(|f| f.load(std::sync::atomic::Ordering::Relaxed));
                if should_fail {
                    let msg = alloc_cstr(l, "sync failed");
                    l.view_mut(vt.unwrap()).set_zErrMsg(Some(msg));
                    return SQLITE_ERROR;
                }
                OK
            }
        })),
        xCommit: Some(Arc::new({
            let log = log.clone();
            let store = store.clone();
            move |_l: &mut Library, _vt: Option<Handle<sqlite3_vtab>>| {
                log.lock().unwrap().push("xCommit".into());
                let mut st = store.lock().unwrap();
                st.snapshot = None;
                st.savepoints.clear();
                OK
            }
        })),
        xRollback: Some(Arc::new({
            let log = log.clone();
            let store = store.clone();
            move |_l: &mut Library, _vt: Option<Handle<sqlite3_vtab>>| {
                log.lock().unwrap().push("xRollback".into());
                let mut st = store.lock().unwrap();
                if let Some(snap) = st.snapshot.take() {
                    st.rows = snap;
                }
                st.savepoints.clear();
                OK
            }
        })),
        xRename: Some(Arc::new({
            let log = log.clone();
            move |l: &mut Library, vt: Option<Handle<sqlite3_vtab>>, new_name: Option<&CStr>| {
                let n = new_name.map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
                log.lock().unwrap().push(format!("xRename:{n}"));
                if opts.fail_rename {
                    let msg = alloc_cstr(l, "rename refused");
                    l.view_mut(vt.unwrap()).set_zErrMsg(Some(msg));
                    return SQLITE_ERROR;
                }
                OK
            }
        })),
        xSavepoint: Some(Arc::new({
            let log = log.clone();
            let store = store.clone();
            move |_l: &mut Library, _vt: Option<Handle<sqlite3_vtab>>, sp: i32| {
                log.lock().unwrap().push(format!("xSavepoint:{sp}"));
                if opts.fail_savepoint == Some(sp) {
                    return SQLITE_ERROR;
                }
                let mut st = store.lock().unwrap();
                let cur = st.rows.clone();
                st.savepoints.insert(sp, cur);
                OK
            }
        })),
        xRelease: Some(Arc::new({
            let log = log.clone();
            let store = store.clone();
            move |_l: &mut Library, _vt: Option<Handle<sqlite3_vtab>>, sp: i32| {
                log.lock().unwrap().push(format!("xRelease:{sp}"));
                if opts.fail_release == Some(sp) {
                    return SQLITE_ERROR;
                }
                let mut st = store.lock().unwrap();
                st.savepoints.retain(|&k, _| k < sp);
                OK
            }
        })),
        xRollbackTo: Some(Arc::new({
            let log = log.clone();
            let store = store.clone();
            move |_l: &mut Library, _vt: Option<Handle<sqlite3_vtab>>, sp: i32| {
                log.lock().unwrap().push(format!("xRollbackTo:{sp}"));
                if opts.fail_rollback_to == Some(sp) {
                    return SQLITE_ERROR;
                }
                let mut st = store.lock().unwrap();
                if let Some(snap) = st.savepoints.get(&sp).cloned() {
                    st.rows = snap;
                }
                st.savepoints.retain(|&k, _| k <= sp);
                OK
            }
        })),
        xShadowName: Some(Arc::new(|_l: &mut Library, name: Option<&CStr>| {
            let s = name.and_then(|c| c.to_str().ok()).unwrap_or("");
            if s == "shadow" || s == "data" { 1 } else { 0 }
        })),
        xIntegrity: Some(Arc::new({
            let log = log.clone();
            move |_l: &mut Library, _vt: Option<Handle<sqlite3_vtab>>, schema: Option<&CStr>, tab: Option<&CStr>, _flags: i32, err: &mut Option<CString>| {
                let s = schema.and_then(|c| c.to_str().ok()).unwrap_or("");
                let t = tab.and_then(|c| c.to_str().ok()).unwrap_or("");
                log.lock().unwrap().push(format!("xIntegrity:{s}.{t}"));
                if let Some(msg) = opts.integrity_err {
                    *err = Some(CString::new(msg).unwrap());
                }
                opts.integrity_rc
            }
        })),
        ..Default::default()
    }
}

fn series_module(
    log: Arc<Mutex<Vec<String>>>,
    guard: Option<Arc<DropGuard>>,
) -> sqlite3_module {
    let tables: Arc<Mutex<HashMap<Handle<sqlite3_vtab>, i64>>> = Default::default();
    let cursors: Arc<Mutex<HashMap<Handle<sqlite3_vtab_cursor>, (i64, i64)>>> = Default::default();
    let connect = {
        let tables = tables.clone();
        let log = log.clone();
        let guard = guard.clone();
        move |l: &mut Library,
              db: Option<Handle<sqlite3>>,
              args: &[Option<&CStr>],
              vt: &mut Option<Handle<sqlite3_vtab>>,
              err: &mut Option<CString>|
              -> i32 {
            let _keep = &guard;
            let n = match args.get(3).and_then(|a| a.and_then(|s| s.to_str().ok()?.trim().parse::<i64>().ok())) {
                Some(n) => n,
                None => {
                    *err = Some(c"series: need integer".to_owned());
                    return SQLITE_ERROR;
                }
            };
            if let Err(e) = l.sqlite3_declare_vtab(db.unwrap(), c"CREATE TABLE x(value INTEGER)") {
                return e.code;
            }
            *vt = l.alloc_record::<sqlite3_vtab>();
            tables.lock().unwrap().insert(vt.unwrap(), n);
            log.lock().unwrap().push(format!("series_connect:{n}"));
            OK
        }
    };
    sqlite3_module {
        iVersion: 1,
        xCreate: Some(Arc::new(connect.clone())),
        xConnect: Some(Arc::new(connect)),
        xBestIndex: Some(Arc::new(|l: &mut Library, _vt, info: Option<Handle<sqlite3_index_info>>| {
            let info = info.unwrap();
            l.view_mut(info).set_estimatedCost(5.0);
            l.view_mut(info).set_estimatedRows(5);
            OK
        })),
        xDisconnect: Some(Arc::new({
            let tables = tables.clone();
            let log = log.clone();
            move |l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| {
                tables.lock().unwrap().remove(&vt.unwrap());
                l.free_record(vt.unwrap());
                log.lock().unwrap().push("series_disconnect".into());
                OK
            }
        })),
        xDestroy: Some(Arc::new({
            let tables = tables.clone();
            let log = log.clone();
            move |l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| {
                tables.lock().unwrap().remove(&vt.unwrap());
                l.free_record(vt.unwrap());
                log.lock().unwrap().push("series_destroy".into());
                OK
            }
        })),
        xOpen: Some(Arc::new({
            let tables = tables.clone();
            let cursors = cursors.clone();
            move |l: &mut Library, vt: Option<Handle<sqlite3_vtab>>, cur: &mut Option<Handle<sqlite3_vtab_cursor>>| {
                let n = tables.lock().unwrap()[&vt.unwrap()];
                *cur = l.alloc_record::<sqlite3_vtab_cursor>();
                cursors.lock().unwrap().insert(cur.unwrap(), (0, n));
                OK
            }
        })),
        xClose: Some(Arc::new({
            let cursors = cursors.clone();
            move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                cursors.lock().unwrap().remove(&cur.unwrap());
                l.free_record(cur.unwrap());
                OK
            }
        })),
        xFilter: Some(Arc::new({
            let cursors = cursors.clone();
            move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>, _idx, _s, _a| {
                cursors.lock().unwrap().get_mut(&cur.unwrap()).unwrap().0 = 1;
                OK
            }
        })),
        xNext: Some(Arc::new({
            let cursors = cursors.clone();
            move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                cursors.lock().unwrap().get_mut(&cur.unwrap()).unwrap().0 += 1;
                OK
            }
        })),
        xEof: Some(Arc::new({
            let cursors = cursors.clone();
            move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                let (i, n) = cursors.lock().unwrap()[&cur.unwrap()];
                (i > n) as i32
            }
        })),
        xColumn: Some(Arc::new({
            let cursors = cursors.clone();
            move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, ctx: Option<Handle<sqlite3_context>>, _col| {
                let (i, _) = cursors.lock().unwrap()[&cur.unwrap()];
                l.sqlite3_result_int64(ctx.unwrap(), i);
                OK
            }
        })),
        xRowid: Some(Arc::new({
            let cursors = cursors.clone();
            move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>, rowid: &mut i64| {
                *rowid = cursors.lock().unwrap()[&cur.unwrap()].0;
                OK
            }
        })),
        ..Default::default()
    }
}

pub fn run(case: &str, _dir: &Path) -> Option<String> {
    let out = match case {
        "control_vtab_series" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            l.sqlite3_create_module_v2(db, c"s", series_module(log.clone(), None)).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING s(4)");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT value, rowid FROM t WHERE value >= 2"));
            exec_ok(&mut l, db, "DROP TABLE t");
            l.sqlite3_close(db).unwrap();
            format!("{r} | {}", log.lock().unwrap().join(","))
        }

        "mod_v2_destructor_on_close" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let guard = Arc::new(DropGuard { log: log.clone(), tag: "mod_drop" });
            l.sqlite3_create_module_v2(db, c"s", series_module(log.clone(), Some(guard))).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING s(2)");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT sum(value) FROM t"));
            l.sqlite3_close(db).unwrap();
            format!("{r} | {}", log.lock().unwrap().join(","))
        }

        "mod_v2_replace_same_name" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let g1 = Arc::new(DropGuard { log: log.clone(), tag: "drop_m1" });
            let g2 = Arc::new(DropGuard { log: log.clone(), tag: "drop_m2" });
            l.sqlite3_create_module_v2(db, c"s", series_module(log.clone(), Some(g1))).unwrap();
            l.sqlite3_create_module_v2(db, c"s", series_module(log.clone(), Some(g2))).unwrap();
            let after_replace = log.lock().unwrap().join(",");
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING s(3)");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT count(*) FROM t"));
            l.sqlite3_close(db).unwrap();
            format!("mid={after_replace} | r={r} | end={}", log.lock().unwrap().join(","))
        }

        "mod_v1_create_module_table" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let m = l.table(series_module(log.clone(), None));
            l.sqlite3_create_module(db, c"s", Some(m)).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING s(5)");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT sum(value) FROM t"));
            l.sqlite3_close(db).unwrap();
            format!("{r} | {}", log.lock().unwrap().join(","))
        }

        "mod_drop_modules_keep_and_all" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let ga = Arc::new(DropGuard { log: log.clone(), tag: "drop_a" });
            let gb = Arc::new(DropGuard { log: log.clone(), tag: "drop_b" });
            let gc = Arc::new(DropGuard { log: log.clone(), tag: "drop_c" });
            l.sqlite3_create_module_v2(db, c"ma", series_module(log.clone(), Some(ga))).unwrap();
            l.sqlite3_create_module_v2(db, c"mb", series_module(log.clone(), Some(gb))).unwrap();
            l.sqlite3_create_module_v2(db, c"mc", series_module(log.clone(), Some(gc))).unwrap();
            l.sqlite3_drop_modules(db, Some(&[c"mb"])).unwrap();
            let mut mid: Vec<String> = log.lock().unwrap().clone();
            mid.sort();
            let ea = exec_res(&mut l, db, "CREATE VIRTUAL TABLE ta USING ma(1)").is_err();
            let eb = exec_res(&mut l, db, "CREATE VIRTUAL TABLE tb USING mb(3)").is_ok();
            let r = fmt_rows(query_strs(&mut l, db, "SELECT sum(value) FROM tb"));
            l.sqlite3_drop_modules(db, None).unwrap();
            l.sqlite3_close(db).unwrap();
            let mut end: Vec<String> = log.lock().unwrap().clone();
            end.sort();
            format!("mid={} ea={ea} eb={eb} r={r} end={}", mid.join(","), end.join(","))
        }

        "mod_eponymous_only" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let mut m = series_module(log.clone(), None);
            m.xCreate = None;
            l.sqlite3_create_module_v2(db, c"epo", m).unwrap();
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT value FROM epo(3) ORDER BY value"));
            let r2 = exec_res(&mut l, db, "CREATE VIRTUAL TABLE bad USING epo(3)");
            l.sqlite3_close(db).unwrap();
            format!("q={r1} | c={r2:?} | {}", log.lock().unwrap().join(","))
        }

        "mod_xcreate_args_and_errors" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let seen = Arc::new(Mutex::new(Vec::new()));
            let s1 = seen.clone();
            let mut m = series_module(seen.clone(), None);
            m.xCreate = Some(Arc::new(move |l: &mut Library, db: Option<Handle<sqlite3>>, args: &[Option<&CStr>], vt: &mut Option<Handle<sqlite3_vtab>>, err: &mut Option<CString>| {
                let strs: Vec<String> = args.iter().map(|a| a.map(|c| c.to_string_lossy().into_owned()).unwrap_or_else(|| "NONE".into())).collect();
                s1.lock().unwrap().push(strs.join("|"));
                if args.get(3).and_then(|a| *a).and_then(|c| c.to_str().ok()) == Some("bad_msg") {
                    *err = Some(c"custom create error".to_owned());
                    return SQLITE_ERROR;
                }
                if args.get(3).and_then(|a| *a).and_then(|c| c.to_str().ok()) == Some("bad_nomsg") {
                    return SQLITE_CONSTRAINT;
                }
                l.sqlite3_declare_vtab(db.unwrap(), c"CREATE TABLE x(value INTEGER)").unwrap();
                *vt = l.alloc_record::<sqlite3_vtab>();
                OK
            }));
            l.sqlite3_create_module_v2(db, c"argmod", m).unwrap();
            let e1 = exec_res(&mut l, db, "CREATE VIRTUAL TABLE t1 USING argmod(bad_msg)");
            let e2 = exec_res(&mut l, db, "CREATE VIRTUAL TABLE t2 USING argmod(bad_nomsg)");
            let ok = exec_res(&mut l, db, "CREATE VIRTUAL TABLE temp.t3 USING argmod(alpha, 'beta')");
            l.sqlite3_close(db).unwrap();
            format!("e1={e1:?} e2={e2:?} ok={ok:?} seen={}", seen.lock().unwrap().join(";"))
        }

        "mod_xconnect_reuse_and_err" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let mut m = series_module(log.clone(), None);
            m.xConnect = Some(Arc::new({
                let log = log.clone();
                move |_l, _db, _args, _vt, err: &mut Option<CString>| {
                    log.lock().unwrap().push("xConnect_called".into());
                    *err = Some(c"connect boom".to_owned());
                    SQLITE_ERROR
                }
            }));
            l.sqlite3_create_module_v2(db, c"cm", m).unwrap();
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT * FROM cm(2)"));
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING cm(2)");
            l.sqlite3_close(db).unwrap();
            format!("epo={r1} | {}", log.lock().unwrap().join(","))
        }

        "mod_declare_vtab_errors" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let outside = l.sqlite3_declare_vtab(db, c"CREATE TABLE x(a INT)").map_err(|e| fmt_ox_err(&e));
            let mut m = series_module(Arc::default(), None);
            m.xCreate = Some(Arc::new(|l: &mut Library, db: Option<Handle<sqlite3>>, _a, _vt, err: &mut Option<CString>| {
                if let Err(e) = l.sqlite3_declare_vtab(db.unwrap(), c"NOT VALID SQL") {
                    *err = Some(CString::new(format!("decl:{}", e.code)).unwrap());
                    return e.code;
                }
                OK
            }));
            l.sqlite3_create_module_v2(db, c"baddecl", m).unwrap();
            let inside = exec_res(&mut l, db, "CREATE VIRTUAL TABLE t USING baddecl");
            l.sqlite3_close(db).unwrap();
            format!("out={outside:?} in={inside:?}")
        }

        "bestindex_constraints_and_omit" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let seen = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            {
                let mut st = store.lock().unwrap();
                st.rows.insert(1, RowData { a: 10, b: "alpha".into() });
                st.rows.insert(2, RowData { a: 20, b: "beta".into() });
                st.rows.insert(3, RowData { a: 10, b: "gamma".into() });
            }
            let mut m = mem_module(seen.clone(), store, MemOpts::default(), None);
            m.xBestIndex = Some(Arc::new({
                let seen = seen.clone();
                move |l: &mut Library, _vt, info: Option<Handle<sqlite3_index_info>>| {
                    let info = info.unwrap();
                    let (n, cons, usage) = {
                        let v = l.view(info);
                        (v.nConstraint(), v.aConstraint(), v.aConstraintUsage())
                    };
                    let mut list = Vec::new();
                    let mut argv = 0;
                    for i in 0..n {
                        let c: Handle<sqlite3_index_constraint> = l.element(cons.unwrap(), i as usize);
                        let cv = l.view(c);
                        list.push(format!("{}:{}:{}", cv.iColumn(), cv.op(), cv.usable()));
                        if cv.usable() != 0 && cv.iColumn() == 0 && cv.op() == SQLITE_INDEX_CONSTRAINT_EQ as u8 {
                            let u: Handle<sqlite3_index_constraint_usage> = l.element(usage.unwrap(), i as usize);
                            argv += 1;
                            l.view_mut(u).set_argvIndex(argv);
                            l.view_mut(u).set_omit(1);
                            l.view_mut(info).set_idxNum(99);
                        }
                    }
                    list.sort();
                    seen.lock().unwrap().push(list.join(","));
                    OK
                }
            }));
            let orig_xfilter = m.xFilter.take().unwrap();
            m.xFilter = Some(Arc::new(move |l: &mut Library, cur, idx, s, argv| {
                if idx == 99 {
                    // Return ALL rows intentionally even though a=10 was omitted!
                    return orig_xfilter(l, cur, 0, s, &[]);
                }
                orig_xfilter(l, cur, idx, s, argv)
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT a, b FROM t WHERE a = 10 AND b != 'beta' ORDER BY b"));
            l.sqlite3_close(db).unwrap();
            format!("r={r} | seen={}", seen.lock().unwrap().join(";"))
        }

        "bestindex_idxnum_and_idxstr_free" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let seen = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(1, RowData { a: 7, b: "ok".into() });
            let mut m = mem_module(seen.clone(), store, MemOpts::default(), None);
            m.xBestIndex = Some(Arc::new(|l: &mut Library, _vt, info: Option<Handle<sqlite3_index_info>>| {
                let info = info.unwrap();
                let s = alloc_cstr(l, "plan_42_tag");
                let mut vm = l.view_mut(info);
                vm.set_idxNum(42);
                vm.set_idxStr(Some(s));
                vm.set_needToFreeIdxStr(1);
                OK
            }));
            let base_xf = m.xFilter.take().unwrap();
            m.xFilter = Some(Arc::new({
                let seen = seen.clone();
                move |l: &mut Library, cur, idx, s: Option<&CStr>, argv| {
                    seen.lock().unwrap().push(format!("{idx}:{}", s.map(|c| c.to_string_lossy().into_owned()).unwrap_or_else(|| "NONE".into())));
                    base_xf(l, cur, idx, s, argv)
                }
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT a, b FROM t"));
            l.sqlite3_close(db).unwrap();
            format!("r={r} | seen={}", seen.lock().unwrap().join(","))
        }

        "bestindex_orderby_consumed" | "bestindex_orderby_not_consumed" => {
            let consume = case == "bestindex_orderby_consumed";
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let ob_seen = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            {
                let mut st = store.lock().unwrap();
                st.rows.insert(1, RowData { a: 30, b: "c".into() });
                st.rows.insert(2, RowData { a: 10, b: "a".into() });
                st.rows.insert(3, RowData { a: 20, b: "b".into() });
            }
            let mut m = mem_module(ob_seen.clone(), store, MemOpts::default(), None);
            m.xBestIndex = Some(Arc::new({
                let ob_seen = ob_seen.clone();
                move |l: &mut Library, _vt, info: Option<Handle<sqlite3_index_info>>| {
                    let info = info.unwrap();
                    let (n, ob) = {
                        let v = l.view(info);
                        (v.nOrderBy(), v.aOrderBy())
                    };
                    for i in 0..n {
                        let o: Handle<sqlite3_index_orderby> = l.element(ob.unwrap(), i as usize);
                        let ov = l.view(o);
                        ob_seen.lock().unwrap().push(format!("{}:{}", ov.iColumn(), ov.desc()));
                    }
                    if consume && n > 0 {
                        l.view_mut(info).set_orderByConsumed(1);
                    }
                    OK
                }
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            // When orderByConsumed=1, table yields rowids 1,2,3 (30,10,20) without re-sort;
            // when orderByConsumed=0, SQLite sorts to 10,20,30.
            let r = fmt_rows(query_strs(&mut l, db, "SELECT a, b FROM t ORDER BY a ASC, b DESC"));
            l.sqlite3_close(db).unwrap();
            format!("r={r} | ob={}", ob_seen.lock().unwrap().join(","))
        }

        "bestindex_colused_bitmask_70_cols" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let masks = Arc::new(Mutex::new(Vec::new()));
            let mut m = series_module(Arc::default(), None);
            let cols_sql: String = (0..70).map(|i| format!("c{i} INT")).collect::<Vec<_>>().join(",");
            let decl = CString::new(format!("CREATE TABLE x({cols_sql})")).unwrap();
            m.xCreate = Some(Arc::new(move |l: &mut Library, db: Option<Handle<sqlite3>>, _a, vt: &mut Option<Handle<sqlite3_vtab>>, _e| {
                l.sqlite3_declare_vtab(db.unwrap(), &decl).unwrap();
                *vt = l.alloc_record::<sqlite3_vtab>();
                OK
            }));
            m.xConnect = m.xCreate.clone();
            m.xBestIndex = Some(Arc::new({
                let masks = masks.clone();
                move |l: &mut Library, _vt, info: Option<Handle<sqlite3_index_info>>| {
                    let cu = l.view(info.unwrap()).colUsed();
                    masks.lock().unwrap().push(format!("{cu:#x}"));
                    OK
                }
            }));
            m.xOpen = Some(Arc::new(|l: &mut Library, _vt, cur: &mut Option<Handle<sqlite3_vtab_cursor>>| {
                *cur = l.alloc_record::<sqlite3_vtab_cursor>();
                OK
            }));
            m.xClose = Some(Arc::new(|l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                l.free_record(cur.unwrap());
                OK
            }));
            m.xFilter = Some(Arc::new(|_l, _cur, _i, _s, _a| OK));
            m.xEof = Some(Arc::new(|_l, _cur| 1));
            m.xDisconnect = Some(Arc::new(|l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| {
                l.free_record(vt.unwrap());
                OK
            }));
            m.xDestroy = m.xDisconnect.clone();
            l.sqlite3_create_module_v2(db, c"w", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING w");
            exec_ok(&mut l, db, "SELECT c0, c5, c62 FROM t");
            exec_ok(&mut l, db, "SELECT c63 FROM t");
            exec_ok(&mut l, db, "SELECT c69 FROM t");
            exec_ok(&mut l, db, "SELECT count(*) FROM t");
            l.sqlite3_close(db).unwrap();
            let x = masks.lock().unwrap().join(",");
            x
        }

        "bestindex_idxflags_scan_unique" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let store = Arc::new(Mutex::new(MemStore::default()));
            {
                let mut st = store.lock().unwrap();
                st.rows.insert(1, RowData { a: 1, b: "one".into() });
                st.rows.insert(2, RowData { a: 2, b: "two".into() });
            }
            let mut m = mem_module(Arc::default(), store, MemOpts { omit_eq_a: true, ..Default::default() }, None);
            let base_bi = m.xBestIndex.take().unwrap();
            m.xBestIndex = Some(Arc::new(move |l: &mut Library, vt, info: Option<Handle<sqlite3_index_info>>| {
                let rc = base_bi(l, vt, info);
                let info = info.unwrap();
                if l.view(info).idxNum() == 1 {
                    l.view_mut(info).set_idxFlags(SQLITE_INDEX_SCAN_UNIQUE);
                }
                rc
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT a, b FROM t WHERE a = 2"));
            let eqp = fmt_rows(query_strs(&mut l, db, "EXPLAIN QUERY PLAN SELECT a, b FROM t WHERE a = 2"));
            l.sqlite3_close(db).unwrap();
            format!("r={r} | eqp={eqp}")
        }

        "bestindex_vtab_in_all_at_once" | "bestindex_vtab_in_null_and_empty" | "bestindex_vtab_in_disabled_with_zero" => {
            let is_zero = case == "bestindex_vtab_in_disabled_with_zero";
            let is_null_empty = case == "bestindex_vtab_in_null_and_empty";
            let is_all = case == "bestindex_vtab_in_all_at_once";
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            {
                let mut st = store.lock().unwrap();
                for k in [5, 10, 15, 20, 30] {
                    st.rows.insert(k, RowData { a: k, b: format!("v{k}") });
                }
            }
            let mut m = mem_module(log.clone(), store.clone(), MemOpts::default(), None);
            m.xBestIndex = Some(Arc::new({
                let log = log.clone();
                move |l: &mut Library, _vt, info: Option<Handle<sqlite3_index_info>>| {
                    let info = info.unwrap();
                    let (n, cons, usage) = {
                        let v = l.view(info);
                        (v.nConstraint(), v.aConstraint(), v.aConstraintUsage())
                    };
                    for i in 0..n {
                        let c: Handle<sqlite3_index_constraint> = l.element(cons.unwrap(), i as usize);
                        let cv = l.view(c);
                        if cv.usable() != 0 && cv.iColumn() == 0 && cv.op() == SQLITE_INDEX_CONSTRAINT_EQ as u8 {
                            let probe = l.sqlite3_vtab_in(info, i, -1);
                            let res = if is_zero {
                                let _ = l.sqlite3_vtab_in(info, i, 1);
                                l.sqlite3_vtab_in(info, i, 0);
                                0
                            } else {
                                l.sqlite3_vtab_in(info, i, 1)
                            };
                            log.lock().unwrap().push(format!("in_probe={probe},res={res}"));
                            let u: Handle<sqlite3_index_constraint_usage> = l.element(usage.unwrap(), i as usize);
                            l.view_mut(u).set_argvIndex(1);
                            l.view_mut(u).set_omit(1);
                            l.view_mut(info).set_idxNum(if is_zero { 2 } else { 1 });
                        }
                    }
                    OK
                }
            }));
            let cursors_in: Arc<Mutex<HashMap<Handle<sqlite3_vtab_cursor>, (Vec<(i64, RowData)>, usize)>>> = Default::default();
            m.xOpen = Some(Arc::new({
                let c = cursors_in.clone();
                move |l: &mut Library, _vt, cur: &mut Option<Handle<sqlite3_vtab_cursor>>| {
                    *cur = l.alloc_record::<sqlite3_vtab_cursor>();
                    c.lock().unwrap().insert(cur.unwrap(), (Vec::new(), 0));
                    OK
                }
            }));
            m.xClose = Some(Arc::new({
                let c = cursors_in.clone();
                move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                    c.lock().unwrap().remove(&cur.unwrap());
                    l.free_record(cur.unwrap());
                    OK
                }
            }));
            m.xFilter = Some(Arc::new({
                let c = cursors_in.clone();
                let st = store.clone();
                let log = log.clone();
                move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, idx, _s, argv| {
                    let mut vals = Vec::new();
                    if idx == 1 && !argv.is_empty() {
                        let mut cur_v = l.sqlite3_vtab_in_first(argv[0]).unwrap();
                        while let Some(v) = cur_v {
                            if l.sqlite3_value_type(v) == Datatype::SQLITE_NULL {
                                log.lock().unwrap().push("elem:NULL".into());
                            } else {
                                let x = l.sqlite3_value_int64(v);
                                log.lock().unwrap().push(format!("elem:{x}"));
                                vals.push(x);
                            }
                            cur_v = l.sqlite3_vtab_in_next(argv[0]).unwrap();
                        }
                    } else if idx == 2 && !argv.is_empty() {
                        let x = l.sqlite3_value_int64(argv[0]);
                        log.lock().unwrap().push(format!("one:{x}"));
                        vals.push(x);
                    }
                    let stg = st.lock().unwrap();
                    let rows: Vec<(i64, RowData)> = stg
                        .rows
                        .iter()
                        .filter(|(_, r)| vals.contains(&r.a))
                        .map(|(&k, r)| (k, r.clone()))
                        .collect();
                    *c.lock().unwrap().get_mut(&cur.unwrap()).unwrap() = (rows, 0);
                    OK
                }
            }));
            m.xNext = Some(Arc::new({
                let c = cursors_in.clone();
                move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                    c.lock().unwrap().get_mut(&cur.unwrap()).unwrap().1 += 1;
                    OK
                }
            }));
            m.xEof = Some(Arc::new({
                let c = cursors_in.clone();
                move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                    let g = c.lock().unwrap();
                    let (rows, i) = &g[&cur.unwrap()];
                    (*i >= rows.len()) as i32
                }
            }));
            m.xColumn = Some(Arc::new({
                let c = cursors_in.clone();
                move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, ctx: Option<Handle<sqlite3_context>>, col| {
                    let row = {
                        let g = c.lock().unwrap();
                        let (rows, i) = &g[&cur.unwrap()];
                        rows[*i].1.clone()
                    };
                    if col == 0 {
                        l.sqlite3_result_int64(ctx.unwrap(), row.a);
                    } else {
                        l.sqlite3_result_text(ctx.unwrap(), Some(row.b.as_bytes()));
                    }
                    OK
                }
            }));
            m.xRowid = Some(Arc::new({
                let c = cursors_in.clone();
                move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>, rid: &mut i64| {
                    let g = c.lock().unwrap();
                    let (rows, i) = &g[&cur.unwrap()];
                    *rid = rows[*i].0;
                    OK
                }
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let sql = if is_all {
                "SELECT a, b FROM t WHERE a IN (30, 10, 20, 10) ORDER BY a"
            } else if is_null_empty {
                "SELECT a FROM t WHERE a IN (5, NULL, 15) ORDER BY a"
            } else {
                "SELECT a, b FROM t WHERE a IN (30, 10) ORDER BY a"
            };
            let r1 = fmt_rows(query_strs(&mut l, db, sql));
            let r2 = if is_null_empty {
                fmt_rows(query_strs(&mut l, db, "SELECT a FROM t WHERE a IN ()"))
            } else {
                String::new()
            };
            l.sqlite3_close(db).unwrap();
            format!("r1={r1} r2={r2} | log={}", log.lock().unwrap().join(","))
        }

        "bestindex_vtab_in_error_non_in" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let errs = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            let mut m = mem_module(errs.clone(), store, MemOpts { omit_eq_a: true, ..Default::default() }, None);
            let base_xf = m.xFilter.take().unwrap();
            m.xFilter = Some(Arc::new({
                let errs = errs.clone();
                move |l: &mut Library, cur, idx, s, argv| {
                    if !argv.is_empty() {
                        let r = l.sqlite3_vtab_in_first(argv[0]).map_err(|e| e.code);
                        errs.lock().unwrap().push(format!("in_first={r:?}"));
                    }
                    base_xf(l, cur, idx, s, argv)
                }
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(&mut l, db, "SELECT * FROM t WHERE a = 10");
            l.sqlite3_close(db).unwrap();
            let x = errs.lock().unwrap().join(",");
            x
        }

        "bestindex_vtab_rhs_value_literals" | "bestindex_vtab_rhs_value_unavailable" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let seen = Arc::new(Mutex::new(Vec::new()));
            let mut m = series_module(Arc::default(), None);
            m.xCreate = Some(Arc::new(|l: &mut Library, db: Option<Handle<sqlite3>>, _a, vt: &mut Option<Handle<sqlite3_vtab>>, _e| {
                l.sqlite3_declare_vtab(db.unwrap(), c"CREATE TABLE x(a INT, b TEXT, c REAL)").unwrap();
                *vt = l.alloc_record::<sqlite3_vtab>();
                OK
            }));
            m.xConnect = m.xCreate.clone();
            m.xOpen = Some(Arc::new(|l: &mut Library, _vt, cur: &mut Option<Handle<sqlite3_vtab_cursor>>| {
                *cur = l.alloc_record::<sqlite3_vtab_cursor>();
                OK
            }));
            m.xClose = Some(Arc::new(|l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                l.free_record(cur.unwrap());
                OK
            }));
            m.xFilter = Some(Arc::new(|_l, _cur, _i, _s, _a| OK));
            m.xEof = Some(Arc::new(|_l, _cur| 1));
            m.xDisconnect = Some(Arc::new(|l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| {
                l.free_record(vt.unwrap());
                OK
            }));
            m.xDestroy = m.xDisconnect.clone();
            m.xBestIndex = Some(Arc::new({
                let seen = seen.clone();
                move |l: &mut Library, _vt, info: Option<Handle<sqlite3_index_info>>| {
                    let info = info.unwrap();
                    let (n, cons) = {
                        let v = l.view(info);
                        (v.nConstraint(), v.aConstraint())
                    };
                    let mut out = Vec::new();
                    for i in 0..n {
                        let c: Handle<sqlite3_index_constraint> = l.element(cons.unwrap(), i as usize);
                        let col = l.view(c).iColumn();
                        let rhs = match l.sqlite3_vtab_rhs_value(info, i) {
                            Ok(None) => "NOTFOUND".to_string(),
                            Ok(Some(v)) => match l.sqlite3_value_type(v) {
                                Datatype::SQLITE_INTEGER => format!("I:{}", l.sqlite3_value_int64(v)),
                                Datatype::SQLITE_FLOAT => format!("F:{:.2}", l.sqlite3_value_double(v)),
                                Datatype::SQLITE_TEXT => format!(
                                    "T:{}",
                                    l.sqlite3_value_text(v).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default()
                                ),
                                Datatype::SQLITE_NULL => "NULL".to_string(),
                                t => format!("TY:{}", t.0),
                            },
                            Err(e) => format!("ERR:{}", e.code),
                        };
                        out.push(format!("{col}={rhs}"));
                    }
                    out.sort();
                    seen.lock().unwrap().push(out.join(","));
                    OK
                }
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            if case == "bestindex_vtab_rhs_value_literals" {
                exec_ok(&mut l, db, "SELECT * FROM t WHERE a = 123 AND b = 'hello' AND c = 3.25");
            } else {
                let (st, _) = l.sqlite3_prepare_v2(db, Some(b"SELECT * FROM t WHERE a = ?1 AND b IS NULL AND c = a + 1")).unwrap();
                let st = st.unwrap();
                l.sqlite3_bind_int64(st, 1, 77).unwrap();
                while l.sqlite3_step(st).unwrap() == Step::Row {}
                l.sqlite3_finalize(st).unwrap();
            }
            l.sqlite3_close(db).unwrap();
            let x = seen.lock().unwrap().join(";");
            x
        }

        "bestindex_vtab_distinct_modes" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let seen = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            for (k, a, b) in [(1, 1, "x"), (2, 1, "y"), (3, 2, "z")] {
                store.lock().unwrap().rows.insert(k, RowData { a, b: b.into() });
            }
            let mut m = mem_module(seen.clone(), store, MemOpts::default(), None);
            m.xBestIndex = Some(Arc::new({
                let seen = seen.clone();
                move |l: &mut Library, _vt, info: Option<Handle<sqlite3_index_info>>| {
                    let info = info.unwrap();
                    let d = l.sqlite3_vtab_distinct(info);
                    seen.lock().unwrap().push(d.to_string());
                    OK
                }
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let r0 = fmt_rows(query_strs(&mut l, db, "SELECT a FROM t WHERE b = 'x'"));
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT a FROM t GROUP BY a ORDER BY a"));
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT DISTINCT a FROM t"));
            let r3 = fmt_rows(query_strs(&mut l, db, "SELECT DISTINCT a FROM t ORDER BY a"));
            l.sqlite3_close(db).unwrap();
            format!("d={} | r={r0}/{r1}/{r2}/{r3}", seen.lock().unwrap().join(","))
        }

        "bestindex_vtab_collation_builtins_and_custom" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            l.sqlite3_create_collation_v2(
                db,
                c"REV",
                TextEncoding::SQLITE_UTF8,
                Some(Box::new(|_l, a, b| match b.cmp(a) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                })),
            ).unwrap();
            let colls = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            let mut m = mem_module(colls.clone(), store, MemOpts::default(), None);
            m.xBestIndex = Some(Arc::new({
                let colls = colls.clone();
                move |l: &mut Library, _vt, info: Option<Handle<sqlite3_index_info>>| {
                    let info = info.unwrap();
                    let n = l.view(info).nConstraint();
                    let mut out = Vec::new();
                    for i in 0..n {
                        let c = l.sqlite3_vtab_collation(info, i).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "NONE".into());
                        out.push(c);
                    }
                    out.sort();
                    colls.lock().unwrap().push(out.join(","));
                    OK
                }
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(&mut l, db, "SELECT * FROM t WHERE b = 'a'");
            exec_ok(&mut l, db, "SELECT * FROM t WHERE b = 'a' COLLATE NOCASE");
            exec_ok(&mut l, db, "SELECT * FROM t WHERE b = 'a' COLLATE RTRIM");
            exec_ok(&mut l, db, "SELECT * FROM t WHERE b = 'a' COLLATE REV");
            l.sqlite3_close(db).unwrap();
            let x = colls.lock().unwrap().join(";");
            x
        }

        "bestindex_constraint_retry_and_err" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let calls = Arc::new(Mutex::new(0i32));
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(1, RowData { a: 5, b: "five".into() });
            let mut m = mem_module(Arc::default(), store, MemOpts::default(), None);
            m.xBestIndex = Some(Arc::new({
                let calls = calls.clone();
                move |l: &mut Library, vt, info: Option<Handle<sqlite3_index_info>>| {
                    let info = info.unwrap();
                    let mut g = calls.lock().unwrap();
                    *g += 1;
                    let n = l.view(info).nConstraint();
                    let cons = l.view(info).aConstraint();
                    for i in 0..n {
                        let c: Handle<sqlite3_index_constraint> = l.element(cons.unwrap(), i as usize);
                        let (usable, op) = { let cv = l.view(c); (cv.usable(), cv.op()) };
                        if usable != 0 && op == SQLITE_INDEX_CONSTRAINT_EQ as u8 {
                            // Refuse constrained plan with SQLITE_CONSTRAINT so SQLite retries without it?
                            // Actually test SQLITE_ERROR with zErrMsg on a==999, and SQLITE_CONSTRAINT when n > 0!
                            if let Ok(Some(v)) = l.sqlite3_vtab_rhs_value(info, i) {
                                if l.sqlite3_value_int64(v) == 999 {
                                    let msg = alloc_cstr(l, "bestindex refused 999");
                                    l.view_mut(vt.unwrap()).set_zErrMsg(Some(msg));
                                    return SQLITE_ERROR;
                                }
                            }
                            return SQLITE_CONSTRAINT;
                        }
                    }
                    OK
                }
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT a FROM t WHERE a = 5"));
            let r2 = exec_res(&mut l, db, "SELECT a FROM t WHERE a = 999");
            l.sqlite3_close(db).unwrap();
            format!("r1={r1} r2={r2:?} calls={}", *calls.lock().unwrap())
        }

        "bestindex_limit_offset_and_pattern_ops" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let ops = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            for k in 1..=5 {
                store.lock().unwrap().rows.insert(k, RowData { a: k, b: format!("item_{k}") });
            }
            let mut m = mem_module(ops.clone(), store, MemOpts::default(), None);
            m.xBestIndex = Some(Arc::new({
                let ops = ops.clone();
                move |l: &mut Library, _vt, info: Option<Handle<sqlite3_index_info>>| {
                    let info = info.unwrap();
                    let (n, cons) = { let v = l.view(info); (v.nConstraint(), v.aConstraint()) };
                    let mut list = Vec::new();
                    for i in 0..n {
                        let c: Handle<sqlite3_index_constraint> = l.element(cons.unwrap(), i as usize);
                        let cv = l.view(c);
                        if cv.usable() != 0 {
                            list.push(format!("{}:{}", cv.iColumn(), cv.op()));
                        }
                    }
                    list.sort();
                    ops.lock().unwrap().push(list.join(","));
                    OK
                }
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT a FROM t WHERE b LIKE 'item%' LIMIT 2 OFFSET 1"));
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT a FROM t WHERE b GLOB 'item_[23]'"));
            let r3 = fmt_rows(query_strs(&mut l, db, "SELECT a FROM t WHERE b MATCH 'item'"));
            l.sqlite3_close(db).unwrap();
            format!("r1={r1} r2={r2} r3={r3} | ops={}", ops.lock().unwrap().join(";"))
        }

        "xfilter_error_and_zerrmsg" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let vt_map: Arc<Mutex<HashMap<Handle<sqlite3_vtab_cursor>, Handle<sqlite3_vtab>>>> = Default::default();
            let mut m = mem_module(Arc::default(), Arc::new(Mutex::new(MemStore::default())), MemOpts::default(), None);
            m.xOpen = Some(Arc::new({
                let vm = vt_map.clone();
                move |l: &mut Library, vt, cur: &mut Option<Handle<sqlite3_vtab_cursor>>| {
                    *cur = l.alloc_record::<sqlite3_vtab_cursor>();
                    vm.lock().unwrap().insert(cur.unwrap(), vt.unwrap());
                    OK
                }
            }));
            m.xClose = Some(Arc::new({
                let vm = vt_map.clone();
                move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                    vm.lock().unwrap().remove(&cur.unwrap());
                    l.free_record(cur.unwrap());
                    OK
                }
            }));
            m.xFilter = Some(Arc::new({
                let vm = vt_map.clone();
                move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, _i, _s, _a| {
                    let vt = vm.lock().unwrap()[&cur.unwrap()];
                    let msg = alloc_cstr(l, "filter failed cleanly");
                    l.view_mut(vt).set_zErrMsg(Some(msg));
                    SQLITE_ERROR
                }
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let r = exec_res(&mut l, db, "SELECT * FROM t");
            l.sqlite3_close(db).unwrap();
            format!("{r:?}")
        }

        "xnext_and_xcolumn_errors" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(1, RowData { a: 1, b: "one".into() });
            store.lock().unwrap().rows.insert(2, RowData { a: 2, b: "two".into() });
            let mut m = mem_module(Arc::default(), store, MemOpts::default(), None);
            m.xColumn = Some(Arc::new(|l: &mut Library, _cur, ctx: Option<Handle<sqlite3_context>>, col| {
                if col == 1 {
                    l.sqlite3_result_error(ctx.unwrap(), Some(b"bad column 1"));
                    return SQLITE_ERROR;
                }
                l.sqlite3_result_int64(ctx.unwrap(), 42);
                OK
            }));
            m.xNext = Some(Arc::new(|_l, _cur| SQLITE_IOERR));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let r1 = exec_res(&mut l, db, "SELECT b FROM t");
            let r2 = exec_res(&mut l, db, "SELECT a FROM t");
            l.sqlite3_close(db).unwrap();
            format!("col={r1:?} next={r2:?}")
        }

        "xcolumn_all_types_and_zeroblob" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let mut m = series_module(Arc::default(), None);
            m.xCreate = Some(Arc::new(|l: &mut Library, db: Option<Handle<sqlite3>>, _a, vt: &mut Option<Handle<sqlite3_vtab>>, _e| {
                l.sqlite3_declare_vtab(db.unwrap(), c"CREATE TABLE x(c_null, c_int, c_real, c_text, c_blob, c_zblob)").unwrap();
                *vt = l.alloc_record::<sqlite3_vtab>();
                OK
            }));
            m.xConnect = m.xCreate.clone();
            let cur_row: Arc<Mutex<HashMap<Handle<sqlite3_vtab_cursor>, i64>>> = Default::default();
            m.xOpen = Some(Arc::new({
                let cr = cur_row.clone();
                move |l: &mut Library, _vt, cur: &mut Option<Handle<sqlite3_vtab_cursor>>| {
                    *cur = l.alloc_record::<sqlite3_vtab_cursor>();
                    cr.lock().unwrap().insert(cur.unwrap(), 0);
                    OK
                }
            }));
            m.xClose = Some(Arc::new({
                let cr = cur_row.clone();
                move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                    cr.lock().unwrap().remove(&cur.unwrap());
                    l.free_record(cur.unwrap());
                    OK
                }
            }));
            m.xFilter = Some(Arc::new({
                let cr = cur_row.clone();
                move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>, _i, _s, _a| {
                    *cr.lock().unwrap().get_mut(&cur.unwrap()).unwrap() = 0;
                    OK
                }
            }));
            m.xNext = Some(Arc::new({
                let cr = cur_row.clone();
                move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                    *cr.lock().unwrap().get_mut(&cur.unwrap()).unwrap() += 1;
                    OK
                }
            }));
            m.xEof = Some(Arc::new({
                let cr = cur_row.clone();
                move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                    (cr.lock().unwrap()[&cur.unwrap()] >= 1) as i32
                }
            }));
            m.xColumn = Some(Arc::new(|l: &mut Library, _cur, ctx: Option<Handle<sqlite3_context>>, col| {
                let ctx = ctx.unwrap();
                match col {
                    0 => l.sqlite3_result_null(ctx),
                    1 => l.sqlite3_result_int64(ctx, -9876543210123),
                    2 => l.sqlite3_result_double(ctx, 12.5),
                    3 => l.sqlite3_result_text(ctx, Some(b"hello")),
                    4 => l.sqlite3_result_blob(ctx, Some(&[0xde, 0xad, 0xbe, 0xef])),
                    _ => {
                        let _ = l.sqlite3_result_zeroblob64(ctx, 6);
                    }
                }
                OK
            }));
            m.xRowid = Some(Arc::new(|_l, _cur, rid: &mut i64| { *rid = 1; OK }));
            m.xDisconnect = Some(Arc::new(|l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| { l.free_record(vt.unwrap()); OK }));
            m.xDestroy = m.xDisconnect.clone();
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let r = fmt_rows(query_strs(
                &mut l,
                db,
                "SELECT typeof(c_null), typeof(c_int), c_int, typeof(c_real), c_real, c_text, hex(c_blob), length(c_zblob), hex(c_zblob) FROM t",
            ));
            l.sqlite3_close(db).unwrap();
            r
        }

        "xrowid_negative_and_64bit" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let store = Arc::new(Mutex::new(MemStore::default()));
            {
                let mut st = store.lock().unwrap();
                st.rows.insert(i64::MIN, RowData { a: 1, b: "min".into() });
                st.rows.insert(-42, RowData { a: 2, b: "neg".into() });
                st.rows.insert(0, RowData { a: 3, b: "zero".into() });
                st.rows.insert(1i64 << 52, RowData { a: 4, b: "big".into() });
                st.rows.insert(i64::MAX, RowData { a: 5, b: "max".into() });
            }
            let m = mem_module(Arc::default(), store, MemOpts::default(), None);
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT rowid, a, b FROM t ORDER BY rowid"));
            l.sqlite3_close(db).unwrap();
            r
        }

        "xupdate_insert_auto_and_explicit_rowid" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let store = Arc::new(Mutex::new(MemStore::default()));
            let m = mem_module(Arc::default(), store, MemOpts::default(), None);
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(&mut l, db, "INSERT INTO t(a, b) VALUES (10, 'auto1')");
            let id1 = l.sqlite3_last_insert_rowid(db);
            exec_ok(&mut l, db, "INSERT INTO t(rowid, a, b) VALUES (50, 20, 'exp50')");
            let id2 = l.sqlite3_last_insert_rowid(db);
            exec_ok(&mut l, db, "INSERT INTO t(a, b) VALUES (30, 'auto51')");
            let id3 = l.sqlite3_last_insert_rowid(db);
            let r = fmt_rows(query_strs(&mut l, db, "SELECT rowid, a, b FROM t ORDER BY rowid"));
            l.sqlite3_close(db).unwrap();
            format!("ids={id1},{id2},{id3} | {r}")
        }

        "xupdate_update_nochange_and_rowid_change" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(10, RowData { a: 100, b: "keep_me".into() });
            store.lock().unwrap().rows.insert(20, RowData { a: 200, b: "other".into() });
            let m = mem_module(log.clone(), store, MemOpts { use_nochange: true, ..Default::default() }, None);
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(&mut l, db, "UPDATE t SET a = 101 WHERE rowid = 10");
            exec_ok(&mut l, db, "UPDATE t SET rowid = 99, a = 102 WHERE rowid = 10");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT rowid, a, b FROM t ORDER BY rowid"));
            l.sqlite3_close(db).unwrap();
            format!("r={r} | log={}", log.lock().unwrap().join(","))
        }

        "xupdate_delete_and_last_insert_rowid" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let store = Arc::new(Mutex::new(MemStore::default()));
            let m = mem_module(Arc::default(), store, MemOpts::default(), None);
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(&mut l, db, "INSERT INTO t(rowid, a, b) VALUES (7, 1, 'a'), (8, 2, 'b'), (9, 3, 'c')");
            let id1 = l.sqlite3_last_insert_rowid(db);
            exec_ok(&mut l, db, "DELETE FROM t WHERE rowid = 8");
            let id2 = l.sqlite3_last_insert_rowid(db);
            let r = fmt_rows(query_strs(&mut l, db, "SELECT rowid, a, b FROM t ORDER BY rowid"));
            exec_ok(&mut l, db, "DELETE FROM t");
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT count(*) FROM t"));
            l.sqlite3_close(db).unwrap();
            format!("ids={id1},{id2} | r={r} | after={r2}")
        }

        "xupdate_on_conflict_all_modes" | "xupdate_constraint_support_behavior" => {
            let cs = case == "xupdate_constraint_support_behavior";
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let modes = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            let mut m = mem_module(modes.clone(), store.clone(), MemOpts { constraint_support: cs, ..Default::default() }, None);
            m.xUpdate = Some(Arc::new({
                let modes = modes.clone();
                let store = store.clone();
                move |l: &mut Library, _vt, argv: &[Handle<sqlite3_value>], p_rowid: &mut i64| {
                    if argv.len() == 1 {
                        return OK;
                    }
                    let c = l.sqlite3_vtab_on_conflict(db);
                    modes.lock().unwrap().push(c.0.to_string());
                    let a = l.sqlite3_value_int64(argv[2]);
                    let b = l.sqlite3_value_text(argv[3]).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    let mut st = store.lock().unwrap();
                    if let Some((&dup_k, _)) = st.rows.iter().find(|(_, r)| r.a == a) {
                        if c == ConflictMode::SQLITE_REPLACE {
                            st.rows.remove(&dup_k);
                        } else if c == ConflictMode::SQLITE_IGNORE {
                            return OK;
                        } else {
                            return SQLITE_CONSTRAINT;
                        }
                    }
                    st.next_id += 1;
                    let rid = st.next_id;
                    st.rows.insert(rid, RowData { a, b });
                    *p_rowid = rid;
                    OK
                }
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(&mut l, db, "INSERT INTO t(a, b) VALUES (1, 'first')");
            let e_ign = exec_res(&mut l, db, "INSERT OR IGNORE INTO t(a, b) VALUES (1, 'ign'), (2, 'two')");
            let e_rep = exec_res(&mut l, db, "INSERT OR REPLACE INTO t(a, b) VALUES (1, 'rep')");
            let e_fail = exec_res(&mut l, db, "INSERT OR FAIL INTO t(a, b) VALUES (3, 'three'), (1, 'fail')");
            let e_abort = exec_res(&mut l, db, "INSERT OR ABORT INTO t(a, b) VALUES (4, 'four'), (1, 'abort')");
            exec_ok(&mut l, db, "BEGIN");
            exec_ok(&mut l, db, "INSERT INTO t(a, b) VALUES (5, 'five')");
            let e_rb = exec_res(&mut l, db, "INSERT OR ROLLBACK INTO t(a, b) VALUES (1, 'rb')");
            let _ = exec_res(&mut l, db, "ROLLBACK");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT rowid, a, b FROM t ORDER BY a"));
            l.sqlite3_close(db).unwrap();
            format!(
                "modes={} | ign={e_ign:?} rep={e_rep:?} fail={e_fail:?} abort={e_abort:?} rb={e_rb:?} | r={r}",
                modes.lock().unwrap().join(",")
            )
        }

        "xupdate_returning_clause" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let store = Arc::new(Mutex::new(MemStore::default()));
            let m = mem_module(Arc::default(), store, MemOpts::default(), None);
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let r1 = fmt_rows(query_strs(&mut l, db, "INSERT INTO t(a, b) VALUES (10, 'x'), (20, 'y') RETURNING rowid, a, b"));
            let r2 = fmt_rows(query_strs(&mut l, db, "UPDATE t SET b = 'z' WHERE a = 10 RETURNING rowid, a, b"));
            let r3 = fmt_rows(query_strs(&mut l, db, "DELETE FROM t WHERE a = 20 RETURNING rowid, a, b"));
            l.sqlite3_close(db).unwrap();
            format!("i={r1} | u={r2} | d={r3}")
        }

        "xupdate_without_rowid_vtab" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let store: Arc<Mutex<BTreeMap<String, i64>>> = Default::default();
            let cursors: Arc<Mutex<HashMap<Handle<sqlite3_vtab_cursor>, (Vec<(String, i64)>, usize)>>> = Default::default();
            let connect = |l: &mut Library, db: Option<Handle<sqlite3>>, _a: &[Option<&CStr>], vt: &mut Option<Handle<sqlite3_vtab>>, _e: &mut Option<CString>| {
                l.sqlite3_declare_vtab(db.unwrap(), c"CREATE TABLE x(k TEXT PRIMARY KEY, v INT) WITHOUT ROWID").unwrap();
                *vt = l.alloc_record::<sqlite3_vtab>();
                OK
            };
            let m = sqlite3_module {
                iVersion: 1,
                xCreate: Some(Arc::new(connect)),
                xConnect: Some(Arc::new(connect)),
                xBestIndex: Some(Arc::new(|_l, _vt, _info| OK)),
                xDisconnect: Some(Arc::new(|l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| { l.free_record(vt.unwrap()); OK })),
                xDestroy: Some(Arc::new(|l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| { l.free_record(vt.unwrap()); OK })),
                xOpen: Some(Arc::new({
                    let c = cursors.clone();
                    move |l: &mut Library, _vt, cur: &mut Option<Handle<sqlite3_vtab_cursor>>| {
                        *cur = l.alloc_record::<sqlite3_vtab_cursor>();
                        c.lock().unwrap().insert(cur.unwrap(), (Vec::new(), 0));
                        OK
                    }
                })),
                xClose: Some(Arc::new({
                    let c = cursors.clone();
                    move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                        c.lock().unwrap().remove(&cur.unwrap());
                        l.free_record(cur.unwrap());
                        OK
                    }
                })),
                xFilter: Some(Arc::new({
                    let c = cursors.clone();
                    let s = store.clone();
                    move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>, _i, _s, _a| {
                        let rows: Vec<(String, i64)> = s.lock().unwrap().iter().map(|(k, &v)| (k.clone(), v)).collect();
                        *c.lock().unwrap().get_mut(&cur.unwrap()).unwrap() = (rows, 0);
                        OK
                    }
                })),
                xNext: Some(Arc::new({
                    let c = cursors.clone();
                    move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                        c.lock().unwrap().get_mut(&cur.unwrap()).unwrap().1 += 1;
                        OK
                    }
                })),
                xEof: Some(Arc::new({
                    let c = cursors.clone();
                    move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                        let g = c.lock().unwrap();
                        let (rows, i) = &g[&cur.unwrap()];
                        (*i >= rows.len()) as i32
                    }
                })),
                xColumn: Some(Arc::new({
                    let c = cursors.clone();
                    move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, ctx: Option<Handle<sqlite3_context>>, col| {
                        let (k, v) = {
                            let g = c.lock().unwrap();
                            let (rows, i) = &g[&cur.unwrap()];
                            rows[*i].clone()
                        };
                        if col == 0 {
                            l.sqlite3_result_text(ctx.unwrap(), Some(k.as_bytes()));
                        } else {
                            l.sqlite3_result_int64(ctx.unwrap(), v);
                        }
                        OK
                    }
                })),
                xUpdate: Some(Arc::new({
                    let s = store.clone();
                    move |l: &mut Library, _vt, argv: &[Handle<sqlite3_value>], _rid: &mut i64| {
                        let mut st = s.lock().unwrap();
                        if argv.len() == 1 {
                            let k = l.sqlite3_value_text(argv[0]).unwrap().to_string_lossy().into_owned();
                            st.remove(&k);
                            return OK;
                        }
                        if l.sqlite3_value_type(argv[0]) != Datatype::SQLITE_NULL {
                            let old_k = l.sqlite3_value_text(argv[0]).unwrap().to_string_lossy().into_owned();
                            st.remove(&old_k);
                        }
                        let k = l.sqlite3_value_text(argv[2]).unwrap().to_string_lossy().into_owned();
                        let v = l.sqlite3_value_int64(argv[3]);
                        st.insert(k, v);
                        OK
                    }
                })),
                ..Default::default()
            };
            l.sqlite3_create_module_v2(db, c"wr", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING wr");
            exec_ok(&mut l, db, "INSERT INTO t(k, v) VALUES ('a', 1), ('b', 2)");
            exec_ok(&mut l, db, "UPDATE t SET k = 'c', v = 3 WHERE k = 'a'");
            exec_ok(&mut l, db, "DELETE FROM t WHERE k = 'b'");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT k, v FROM t ORDER BY k"));
            let e_rid = exec_res(&mut l, db, "SELECT rowid FROM t");
            l.sqlite3_close(db).unwrap();
            format!("r={r} | rid={e_rid:?}")
        }

        "vtab_tx_begin_sync_commit_rollback" | "vtab_tx_sync_and_begin_errors" => {
            let err_mode = case == "vtab_tx_sync_and_begin_errors";
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            let sync_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let opts = if err_mode {
                MemOpts { fail_sync_flag: Some(sync_flag.clone()), ..Default::default() }
            } else {
                MemOpts::default()
            };
            let m = mem_module(log.clone(), store.clone(), opts, None);
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            if !err_mode {
                exec_ok(&mut l, db, "BEGIN; SELECT * FROM t; COMMIT;");
                exec_ok(&mut l, db, "BEGIN; INSERT INTO t(a, b) VALUES (1, 'c'); COMMIT;");
                exec_ok(&mut l, db, "BEGIN; INSERT INTO t(a, b) VALUES (2, 'r'); ROLLBACK;");
                let r = fmt_rows(query_strs(&mut l, db, "SELECT a, b FROM t ORDER BY a"));
                l.sqlite3_close(db).unwrap();
                format!("r={r} | log={}", log.lock().unwrap().join(","))
            } else {
                sync_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                let e_sync = exec_res(&mut l, db, "BEGIN; INSERT INTO t(a, b) VALUES (1, 'fail_sync'); COMMIT;");
                let _ = exec_res(&mut l, db, "ROLLBACK");
                sync_flag.store(false, std::sync::atomic::Ordering::Relaxed);
                let r1 = fmt_rows(query_strs(&mut l, db, "SELECT count(*) FROM t"));
                let log2 = Arc::new(Mutex::new(Vec::new()));
                let m2 = mem_module(log2.clone(), Arc::new(Mutex::new(MemStore::default())), MemOpts { fail_begin: true, ..Default::default() }, None);
                l.sqlite3_create_module_v2(db, c"m2", m2).unwrap();
                exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t2 USING m2");
                let e_beg = exec_res(&mut l, db, "BEGIN; INSERT INTO t2(a, b) VALUES (1, 'x');");
                let _ = exec_res(&mut l, db, "ROLLBACK");
                l.sqlite3_close(db).unwrap();
                format!("sync={e_sync:?} r1={r1} beg={e_beg:?} log1={} log2={}", log.lock().unwrap().join(","), log2.lock().unwrap().join(","))
            }
        }

        "vtab_savepoints_nested_and_autocommit" | "vtab_savepoint_error_propagation" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            let opts = if case == "vtab_savepoint_error_propagation" {
                MemOpts { fail_rollback_to: Some(1), ..Default::default() }
            } else {
                MemOpts::default()
            };
            let m = mem_module(log.clone(), store, opts, None);
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            if case == "vtab_savepoints_nested_and_autocommit" {
                exec_ok(&mut l, db, "BEGIN");
                exec_ok(&mut l, db, "INSERT INTO t(a, b) VALUES (1, 'base')");
                exec_ok(&mut l, db, "SAVEPOINT sp1");
                exec_ok(&mut l, db, "INSERT INTO t(a, b) VALUES (2, 'sp1')");
                exec_ok(&mut l, db, "SAVEPOINT sp2");
                exec_ok(&mut l, db, "INSERT INTO t(a, b) VALUES (3, 'sp2')");
                exec_ok(&mut l, db, "ROLLBACK TO sp2");
                exec_ok(&mut l, db, "INSERT INTO t(a, b) VALUES (4, 'after_rb2')");
                exec_ok(&mut l, db, "RELEASE sp2");
                exec_ok(&mut l, db, "ROLLBACK TO sp1");
                exec_ok(&mut l, db, "RELEASE sp1");
                exec_ok(&mut l, db, "COMMIT");
                // Autocommit savepoint
                exec_ok(&mut l, db, "SAVEPOINT auto_sp; INSERT INTO t(a, b) VALUES (5, 'auto'); ROLLBACK TO auto_sp; RELEASE auto_sp;");
                let r = fmt_rows(query_strs(&mut l, db, "SELECT a, b FROM t ORDER BY a"));
                l.sqlite3_close(db).unwrap();
                format!("r={r} | log={}", log.lock().unwrap().join(","))
            } else {
                exec_ok(&mut l, db, "BEGIN");
                exec_ok(&mut l, db, "INSERT INTO t(a, b) VALUES (1, 'base')");
                exec_ok(&mut l, db, "SAVEPOINT sp0");
                exec_ok(&mut l, db, "SAVEPOINT sp1");
                let e = exec_res(&mut l, db, "ROLLBACK TO sp1");
                exec_ok(&mut l, db, "ROLLBACK");
                l.sqlite3_close(db).unwrap();
                format!("e={e:?} | log={}", log.lock().unwrap().join(","))
            }
        }

        "vtab_rename_success_and_error" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(1, RowData { a: 7, b: "ren".into() });
            let m1 = mem_module(log.clone(), store.clone(), MemOpts::default(), None);
            let m2 = mem_module(log.clone(), store, MemOpts { fail_rename: true, ..Default::default() }, None);
            l.sqlite3_create_module_v2(db, c"m1", m1).unwrap();
            l.sqlite3_create_module_v2(db, c"m2", m2).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE vt1 USING m1");
            exec_ok(&mut l, db, "ALTER TABLE vt1 RENAME TO vt2");
            let r_new = fmt_rows(query_strs(&mut l, db, "SELECT a, b FROM vt2"));
            let r_old = exec_res(&mut l, db, "SELECT * FROM vt1");
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE vt3 USING m2");
            let e_ren = exec_res(&mut l, db, "ALTER TABLE vt3 RENAME TO vt4");
            let r_vt3 = fmt_rows(query_strs(&mut l, db, "SELECT a, b FROM vt3"));
            l.sqlite3_close(db).unwrap();
            format!("new={r_new} old={r_old:?} eren={e_ren:?} vt3={r_vt3} | {}", log.lock().unwrap().join(","))
        }

        "vtab_shadow_name_defensive" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let m = mem_module(Arc::default(), Arc::new(Mutex::new(MemStore::default())), MemOpts::default(), None);
            l.sqlite3_create_module_v2(db, c"sh", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE vt USING sh");
            exec_ok(&mut l, db, "CREATE TABLE vt_shadow(x INT)");
            exec_ok(&mut l, db, "CREATE TABLE vt_other(x INT)");
            let mut out = -1;
            l.sqlite3_db_config(db, DbConfig::SQLITE_DBCONFIG_DEFENSIVE, &mut [Arg::Int(1), Arg::OutInt(&mut out)]).unwrap();
            let e_ins_sh = exec_res(&mut l, db, "INSERT INTO vt_shadow VALUES (1)");
            let e_drop_sh = exec_res(&mut l, db, "DROP TABLE vt_shadow");
            let ok_other = exec_res(&mut l, db, "INSERT INTO vt_other VALUES (2)");
            l.sqlite3_db_config(db, DbConfig::SQLITE_DBCONFIG_DEFENSIVE, &mut [Arg::Int(0), Arg::OutInt(&mut out)]).unwrap();
            let ok_after = exec_res(&mut l, db, "INSERT INTO vt_shadow VALUES (3)");
            l.sqlite3_close(db).unwrap();
            format!("def_on={out} ins_sh={e_ins_sh:?} drop_sh={e_drop_sh:?} other={ok_other:?} after={ok_after:?}")
        }

        "vtab_integrity_v4_ok_and_corrupt" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let m_ok = mem_module(log.clone(), Arc::new(Mutex::new(MemStore::default())), MemOpts { integrity_rc: OK, ..Default::default() }, None);
            let m_bad = mem_module(log.clone(), Arc::new(Mutex::new(MemStore::default())), MemOpts { integrity_err: Some("corrupt vtab row 3"), integrity_rc: OK, ..Default::default() }, None);
            l.sqlite3_create_module_v2(db, c"mok", m_ok).unwrap();
            l.sqlite3_create_module_v2(db, c"mbad", m_bad).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE tok USING mok");
            let ic1 = fmt_rows(query_strs(&mut l, db, "PRAGMA integrity_check"));
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE tbad USING mbad");
            let ic2 = fmt_rows(query_strs(&mut l, db, "PRAGMA integrity_check"));
            let qc2 = fmt_rows(query_strs(&mut l, db, "PRAGMA quick_check"));
            l.sqlite3_close(db).unwrap();
            format!("ic1={ic1} | ic2={ic2} | qc2={qc2} | log={}", log.lock().unwrap().join(","))
        }

        "vtab_config_innocuous_directonly_misuse" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let misuse = l.sqlite3_vtab_config(db, VtabConfig::SQLITE_VTAB_INNOCUOUS, &mut []).map_err(|e| e.code);
            let m_def = mem_module(Arc::default(), Arc::new(Mutex::new(MemStore::default())), MemOpts::default(), None);
            let m_inn = mem_module(Arc::default(), Arc::new(Mutex::new(MemStore::default())), MemOpts { innocuous: true, ..Default::default() }, None);
            let m_dir = mem_module(Arc::default(), Arc::new(Mutex::new(MemStore::default())), MemOpts { directonly: true, ..Default::default() }, None);
            l.sqlite3_create_module_v2(db, c"mdef", m_def).unwrap();
            l.sqlite3_create_module_v2(db, c"minn", m_inn).unwrap();
            l.sqlite3_create_module_v2(db, c"mdir", m_dir).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE tdef USING mdef");
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE tinn USING minn");
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE tdir USING mdir");
            exec_ok(&mut l, db, "CREATE VIEW vdef AS SELECT a FROM tdef");
            exec_ok(&mut l, db, "CREATE VIEW vinn AS SELECT a FROM tinn");
            exec_ok(&mut l, db, "CREATE VIEW vdir AS SELECT a FROM tdir");
            let r_dir_default = exec_res(&mut l, db, "SELECT * FROM vdir");
            exec_ok(&mut l, db, "PRAGMA trusted_schema = 0");
            let r_def_untrusted = exec_res(&mut l, db, "SELECT * FROM vdef");
            let r_inn_untrusted = exec_res(&mut l, db, "SELECT * FROM vinn");
            l.sqlite3_close(db).unwrap();
            format!("mis={misuse:?} dir={r_dir_default:?} def_u={r_def_untrusted:?} inn_u={r_inn_untrusted:?}")
        }

        "vtab_config_uses_all_schemas" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let rc_mis = match l.sqlite3_vtab_config(db, VtabConfig::SQLITE_VTAB_USES_ALL_SCHEMAS, &mut []) {
                Ok(()) => OK,
                Err(e) => e.code,
            };
            let m = mem_module(Arc::default(), Arc::new(Mutex::new(MemStore::default())), MemOpts { uses_all_schemas: true, ..Default::default() }, None);
            l.sqlite3_create_module_v2(db, c"ma", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE ta USING ma");
            exec_ok(&mut l, db, "INSERT INTO ta(a, b) VALUES (1, 'one')");
            exec_ok(&mut l, db, "ATTACH ':memory:' AS aux; CREATE TABLE aux.u(k INT); INSERT INTO aux.u VALUES (1);");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT ta.a, ta.b FROM ta JOIN aux.u ON ta.a = u.k"));
            l.sqlite3_close(db).unwrap();
            format!("mis={rc_mis} r={r}")
        }

        "vtab_xdestroy_error_keeps_table" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(1, RowData { a: 42, b: "kept".into() });
            let m = mem_module(log.clone(), store, MemOpts { fail_destroy: true, ..Default::default() }, None);
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let e_drop = exec_res(&mut l, db, "DROP TABLE t");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT a, b FROM t"));
            l.sqlite3_close(db).unwrap();
            format!("drop={e_drop:?} r={r} log={}", log.lock().unwrap().join(","))
        }

        "vtab_savepoint_and_release_errors" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let l1 = Arc::new(Mutex::new(Vec::new()));
            let l2 = Arc::new(Mutex::new(Vec::new()));
            let m1 = mem_module(l1.clone(), Arc::new(Mutex::new(MemStore::default())), MemOpts { fail_savepoint: Some(0), ..Default::default() }, None);
            let m2 = mem_module(l2.clone(), Arc::new(Mutex::new(MemStore::default())), MemOpts { fail_release: Some(0), ..Default::default() }, None);
            l.sqlite3_create_module_v2(db, c"m1", m1).unwrap();
            l.sqlite3_create_module_v2(db, c"m2", m2).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t1 USING m1");
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t2 USING m2");
            exec_ok(&mut l, db, "BEGIN");
            exec_ok(&mut l, db, "INSERT INTO t1(a, b) VALUES (1, 'ok')");
            let e_sp = exec_res(&mut l, db, "SAVEPOINT s0");
            let _ = exec_res(&mut l, db, "ROLLBACK");
            exec_ok(&mut l, db, "BEGIN");
            exec_ok(&mut l, db, "INSERT INTO t2(a, b) VALUES (2, 'ok2')");
            exec_ok(&mut l, db, "SAVEPOINT r0");
            exec_ok(&mut l, db, "INSERT INTO t2(a, b) VALUES (3, 'in_sp')");
            let e_rel = exec_res(&mut l, db, "RELEASE r0");
            let _ = exec_res(&mut l, db, "ROLLBACK");
            l.sqlite3_close(db).unwrap();
            format!("sp={e_sp:?} rel={e_rel:?} l1={} l2={}", l1.lock().unwrap().join(","), l2.lock().unwrap().join(","))
        }

        "bestindex_idxstr_static_and_argv_order" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            store.lock().unwrap().rows.insert(1, RowData { a: 10, b: "ten".into() });
            store.lock().unwrap().rows.insert(2, RowData { a: 20, b: "twenty".into() });
            let mut m = mem_module(Arc::default(), store.clone(), MemOpts::default(), None);
            m.xBestIndex = Some(Arc::new(|l: &mut Library, _vt, info: Option<Handle<sqlite3_index_info>>| {
                let info = info.unwrap();
                let (n, cons, usage) = {
                    let v = l.view(info);
                    (v.nConstraint(), v.aConstraint(), v.aConstraintUsage())
                };
                for i in 0..n {
                    let c: Handle<sqlite3_index_constraint> = l.element(cons.unwrap(), i as usize);
                    let (usable, op, col) = {
                        let cv = l.view(c);
                        (cv.usable(), cv.op(), cv.iColumn())
                    };
                    let u: Handle<sqlite3_index_constraint_usage> = l.element(usage.unwrap(), i as usize);
                    if usable != 0 && op == SQLITE_INDEX_CONSTRAINT_EQ as u8 {
                        if col == 0 {
                            l.view_mut(u).set_argvIndex(2);
                            l.view_mut(u).set_omit(1);
                        } else if col == 1 {
                            l.view_mut(u).set_argvIndex(1);
                            l.view_mut(u).set_omit(1);
                        }
                    }
                }
                let s = alloc_cstr(l, "static_77");
                let mut vm = l.view_mut(info);
                vm.set_idxNum(77);
                vm.set_idxStr(Some(s));
                vm.set_needToFreeIdxStr(0);
                OK
            }));
            let cursors_r: Arc<Mutex<HashMap<Handle<sqlite3_vtab_cursor>, (Vec<(i64, RowData)>, usize)>>> = Default::default();
            m.xOpen = Some(Arc::new({
                let c = cursors_r.clone();
                move |l: &mut Library, _vt, cur: &mut Option<Handle<sqlite3_vtab_cursor>>| {
                    *cur = l.alloc_record::<sqlite3_vtab_cursor>();
                    c.lock().unwrap().insert(cur.unwrap(), (Vec::new(), 0));
                    OK
                }
            }));
            m.xClose = Some(Arc::new({
                let c = cursors_r.clone();
                move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                    c.lock().unwrap().remove(&cur.unwrap());
                    l.free_record(cur.unwrap());
                    OK
                }
            }));
            m.xFilter = Some(Arc::new({
                let c = cursors_r.clone();
                let st = store.clone();
                let log = log.clone();
                move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, idx, s: Option<&CStr>, argv| {
                    let sn = s.map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
                    let a0 = argv.first().and_then(|v| l.sqlite3_value_text(*v)).map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|| "-".into());
                    let a1 = argv.get(1).map(|v| l.sqlite3_value_int64(*v)).unwrap_or(-1);
                    log.lock().unwrap().push(format!("{idx}:{sn}:{a0}:{a1}"));
                    let rows: Vec<(i64, RowData)> = st.lock().unwrap().rows.iter().filter(|(_, r)| r.a == a1 && r.b == a0).map(|(&k, r)| (k, r.clone())).collect();
                    *c.lock().unwrap().get_mut(&cur.unwrap()).unwrap() = (rows, 0);
                    OK
                }
            }));
            m.xNext = Some(Arc::new({ let c = cursors_r.clone(); move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| { c.lock().unwrap().get_mut(&cur.unwrap()).unwrap().1 += 1; OK } }));
            m.xEof = Some(Arc::new({ let c = cursors_r.clone(); move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| { let g = c.lock().unwrap(); let (r, i) = &g[&cur.unwrap()]; (*i >= r.len()) as i32 } }));
            m.xColumn = Some(Arc::new({
                let c = cursors_r.clone();
                move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, ctx: Option<Handle<sqlite3_context>>, col| {
                    let row = { let g = c.lock().unwrap(); let (r, i) = &g[&cur.unwrap()]; r[*i].1.clone() };
                    if col == 0 { l.sqlite3_result_int64(ctx.unwrap(), row.a); } else { l.sqlite3_result_text(ctx.unwrap(), Some(row.b.as_bytes())); }
                    OK
                }
            }));
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            let (st, _) = l.sqlite3_prepare_v2(db, Some(b"SELECT a, b FROM t WHERE a = ?1 AND b = ?2")).unwrap();
            let st = st.unwrap();
            l.sqlite3_bind_int64(st, 1, 10).unwrap();
            l.sqlite3_bind_text(st, 2, Some(b"ten")).unwrap();
            let mut rows1 = Vec::new();
            while l.sqlite3_step(st).unwrap() == Step::Row {
                rows1.push(format!("{}|{}", l.sqlite3_column_int64(st, 0), l.sqlite3_column_text(st, 1).unwrap().to_string_lossy()));
            }
            l.sqlite3_reset(st).unwrap();
            l.sqlite3_bind_int64(st, 1, 20).unwrap();
            l.sqlite3_bind_text(st, 2, Some(b"twenty")).unwrap();
            let mut rows2 = Vec::new();
            while l.sqlite3_step(st).unwrap() == Step::Row {
                rows2.push(format!("{}|{}", l.sqlite3_column_int64(st, 0), l.sqlite3_column_text(st, 1).unwrap().to_string_lossy()));
            }
            l.sqlite3_finalize(st).unwrap();
            l.sqlite3_close(db).unwrap();
            format!("r1={} r2={} log={}", rows1.join(";"), rows2.join(";"), log.lock().unwrap().join(","))
        }

        "vtab_hidden_columns_and_declare" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(Mutex::new(MemStore::default()));
            let cursors_h: Arc<Mutex<HashMap<Handle<sqlite3_vtab_cursor>, (Vec<(i64, RowData)>, usize)>>> = Default::default();
            let mut m = mem_module(Arc::default(), store.clone(), MemOpts::default(), None);
            m.xCreate = Some(Arc::new(|l: &mut Library, db: Option<Handle<sqlite3>>, _a, vt: &mut Option<Handle<sqlite3_vtab>>, _e| {
                l.sqlite3_declare_vtab(db.unwrap(), c"CREATE TABLE x(a INT, h INT HIDDEN, b TEXT)").unwrap();
                *vt = l.alloc_record::<sqlite3_vtab>();
                OK
            }));
            m.xConnect = m.xCreate.clone();
            m.xOpen = Some(Arc::new({ let c = cursors_h.clone(); move |l: &mut Library, _vt, cur: &mut Option<Handle<sqlite3_vtab_cursor>>| { *cur = l.alloc_record::<sqlite3_vtab_cursor>(); c.lock().unwrap().insert(cur.unwrap(), (Vec::new(), 0)); OK } }));
            m.xClose = Some(Arc::new({ let c = cursors_h.clone(); move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| { c.lock().unwrap().remove(&cur.unwrap()); l.free_record(cur.unwrap()); OK } }));
            m.xFilter = Some(Arc::new({ let c = cursors_h.clone(); let st = store.clone(); move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>, _i, _s, _a| { let rows: Vec<(i64, RowData)> = st.lock().unwrap().rows.iter().map(|(&k, r)| (k, r.clone())).collect(); *c.lock().unwrap().get_mut(&cur.unwrap()).unwrap() = (rows, 0); OK } }));
            m.xNext = Some(Arc::new({ let c = cursors_h.clone(); move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| { c.lock().unwrap().get_mut(&cur.unwrap()).unwrap().1 += 1; OK } }));
            m.xEof = Some(Arc::new({ let c = cursors_h.clone(); move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| { let g = c.lock().unwrap(); let (r, i) = &g[&cur.unwrap()]; (*i >= r.len()) as i32 } }));
            m.xColumn = Some(Arc::new({
                let c = cursors_h.clone();
                move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, ctx: Option<Handle<sqlite3_context>>, col| {
                    let row = { let g = c.lock().unwrap(); let (r, i) = &g[&cur.unwrap()]; r[*i].1.clone() };
                    match col {
                        0 => l.sqlite3_result_int64(ctx.unwrap(), row.a),
                        1 => l.sqlite3_result_int64(ctx.unwrap(), row.a * 10),
                        _ => l.sqlite3_result_text(ctx.unwrap(), Some(row.b.as_bytes())),
                    }
                    OK
                }
            }));
            m.xUpdate = Some(Arc::new({
                let st = store.clone();
                let log = log.clone();
                move |l: &mut Library, _vt, argv: &[Handle<sqlite3_value>], p_rowid: &mut i64| {
                    if argv.len() == 1 { return OK; }
                    let a = l.sqlite3_value_int64(argv[2]);
                    let h = if l.sqlite3_value_type(argv[3]) == Datatype::SQLITE_NULL { -1 } else { l.sqlite3_value_int64(argv[3]) };
                    let b = l.sqlite3_value_text(argv[4]).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    log.lock().unwrap().push(format!("ins:{a}:{h}:{b}"));
                    let mut stg = st.lock().unwrap();
                    stg.next_id += 1;
                    let id = stg.next_id;
                    stg.rows.insert(id, RowData { a, b });
                    *p_rowid = id;
                    OK
                }
            }));
            l.sqlite3_create_module_v2(db, c"mh", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE th USING mh");
            exec_ok(&mut l, db, "INSERT INTO th VALUES (1, 'v1')");
            exec_ok(&mut l, db, "INSERT INTO th(a, h, b) VALUES (2, 99, 'v2')");
            let star = fmt_rows(query_strs(&mut l, db, "SELECT * FROM th ORDER BY a"));
            let all = fmt_rows(query_strs(&mut l, db, "SELECT a, h, b FROM th ORDER BY a"));
            l.sqlite3_close(db).unwrap();
            format!("star={star} | all={all} | log={}", log.lock().unwrap().join(","))
        }

        "vtab_xintegrity_error_rc" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            let m1 = mem_module(log.clone(), Arc::new(Mutex::new(MemStore::default())), MemOpts { integrity_rc: SQLITE_CORRUPT, integrity_err: Some("bad magic"), ..Default::default() }, None);
            let m2 = mem_module(log.clone(), Arc::new(Mutex::new(MemStore::default())), MemOpts { integrity_rc: SQLITE_CORRUPT, integrity_err: None, ..Default::default() }, None);
            l.sqlite3_create_module_v2(db, c"m1", m1).unwrap();
            l.sqlite3_create_module_v2(db, c"m2", m2).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t1 USING m1");
            let r1 = fmt_rows(query_strs(&mut l, db, "PRAGMA integrity_check"));
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t2 USING m2");
            let r2 = fmt_rows(query_strs(&mut l, db, "PRAGMA integrity_check"));
            l.sqlite3_close(db).unwrap();
            format!("r1={r1} | r2={r2} | log={}", log.lock().unwrap().join(","))
        }

        "vtab_joins_cte_subquery_and_reentrant" => {
            let mut l = Library::new();
            let db = open_mem(&mut l);
            let m = mem_module(Arc::default(), Arc::new(Mutex::new(MemStore::default())), MemOpts::default(), None);
            l.sqlite3_create_module_v2(db, c"m", m).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING m");
            exec_ok(&mut l, db, "INSERT INTO t(a, b) VALUES (1, 'one'), (2, 'two'), (3, 'three')");
            let r1 = fmt_rows(query_strs(
                &mut l,
                db,
                "WITH cte AS (SELECT a, b FROM t WHERE a >= 2) SELECT c1.a, c2.b FROM cte c1 JOIN t c2 ON c1.a = c2.a ORDER BY c1.a",
            ));
            // Re-entrant backing table vtab
            let mut mr = series_module(Arc::default(), None);
            mr.xCreate = Some(Arc::new(|l: &mut Library, db: Option<Handle<sqlite3>>, _a, vt: &mut Option<Handle<sqlite3_vtab>>, _e| {
                let db = db.unwrap();
                l.sqlite3_declare_vtab(db, c"CREATE TABLE x(k INT)").unwrap();
                exec_ok(l, db, "CREATE TABLE IF NOT EXISTS _backing(k INT)");
                exec_ok(l, db, "INSERT INTO _backing VALUES (10), (20)");
                *vt = l.alloc_record::<sqlite3_vtab>();
                OK
            }));
            mr.xConnect = mr.xCreate.clone();
            let cursors: Arc<Mutex<HashMap<Handle<sqlite3_vtab_cursor>, (Vec<i64>, usize)>>> = Default::default();
            mr.xOpen = Some(Arc::new({
                let c = cursors.clone();
                move |l: &mut Library, _vt, cur: &mut Option<Handle<sqlite3_vtab_cursor>>| {
                    *cur = l.alloc_record::<sqlite3_vtab_cursor>();
                    c.lock().unwrap().insert(cur.unwrap(), (Vec::new(), 0));
                    OK
                }
            }));
            mr.xClose = Some(Arc::new({
                let c = cursors.clone();
                move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                    c.lock().unwrap().remove(&cur.unwrap());
                    l.free_record(cur.unwrap());
                    OK
                }
            }));
            mr.xFilter = Some(Arc::new({
                let c = cursors.clone();
                move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, _i, _s, _a| {
                    let rows = query_strs(l, db, "SELECT k FROM _backing ORDER BY k").unwrap();
                    let vals: Vec<i64> = rows.into_iter().map(|r| r[0].parse().unwrap()).collect();
                    *c.lock().unwrap().get_mut(&cur.unwrap()).unwrap() = (vals, 0);
                    OK
                }
            }));
            mr.xNext = Some(Arc::new({
                let c = cursors.clone();
                move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                    c.lock().unwrap().get_mut(&cur.unwrap()).unwrap().1 += 1;
                    OK
                }
            }));
            mr.xEof = Some(Arc::new({
                let c = cursors.clone();
                move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                    let g = c.lock().unwrap();
                    let (rows, i) = &g[&cur.unwrap()];
                    (*i >= rows.len()) as i32
                }
            }));
            mr.xColumn = Some(Arc::new({
                let c = cursors.clone();
                move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, ctx: Option<Handle<sqlite3_context>>, _col| {
                    let v = {
                        let g = c.lock().unwrap();
                        let (rows, i) = &g[&cur.unwrap()];
                        rows[*i]
                    };
                    l.sqlite3_result_int64(ctx.unwrap(), v);
                    OK
                }
            }));
            mr.xRowid = Some(Arc::new({
                let c = cursors.clone();
                move |_l, cur: Option<Handle<sqlite3_vtab_cursor>>, rid: &mut i64| {
                    let g = c.lock().unwrap();
                    let (rows, i) = &g[&cur.unwrap()];
                    *rid = rows[*i];
                    OK
                }
            }));
            mr.xDisconnect = Some(Arc::new(|l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| { l.free_record(vt.unwrap()); OK }));
            mr.xDestroy = mr.xDisconnect.clone();
            l.sqlite3_create_module_v2(db, c"mr", mr).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE tr USING mr");
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT k FROM tr ORDER BY k"));
            l.sqlite3_close(db).unwrap();
            format!("r1={r1} | r2={r2}")
        }

        _ => return None,
    };
    Some(out)
}
