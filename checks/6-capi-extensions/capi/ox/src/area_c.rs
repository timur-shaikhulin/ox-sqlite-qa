use crate::util::*;
use ox_sqlite::*;
use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::path::Path;
use std::sync::{Arc, Mutex};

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

fn fn_sub_make(l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]) {
    let ctx = ctx.unwrap();
    l.sqlite3_result_value(ctx, args[0]);
    let sub = if args.len() > 1 { l.sqlite3_value_int(args[1]) as u32 } else { 42 };
    l.sqlite3_result_subtype(ctx, sub);
}

fn fn_sub_read(l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]) {
    let sub = l.sqlite3_value_subtype(args[0]);
    l.sqlite3_result_int64(ctx.unwrap(), sub as i64);
}

fn fn_sub_pass(l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]) {
    let ctx = ctx.unwrap();
    let sub = l.sqlite3_value_subtype(args[0]);
    l.sqlite3_result_value(ctx, args[0]);
    l.sqlite3_result_subtype(ctx, sub);
}

fn agg_sub_step(l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]) {
    let arg = l.sqlite3_value_int64(args[0]);
    let s = l.sqlite3_aggregate_context(ctx.unwrap(), 8).unwrap();
    let v = i64::from_le_bytes(s[..8].try_into().unwrap()) + arg;
    s[..8].copy_from_slice(&v.to_le_bytes());
}
fn agg_sub_final(l: &mut Library, ctx: Option<Handle<sqlite3_context>>) {
    let ctx = ctx.unwrap();
    let v = l.sqlite3_aggregate_context(ctx, 8).map_or(0, |s| i64::from_le_bytes(s[..8].try_into().unwrap()));
    l.sqlite3_result_int64(ctx, v);
    l.sqlite3_result_subtype(ctx, 77);
}
fn win_sub_val(l: &mut Library, ctx: Option<Handle<sqlite3_context>>) {
    let ctx = ctx.unwrap();
    let v = l.sqlite3_aggregate_context(ctx, 8).map_or(0, |s| i64::from_le_bytes(s[..8].try_into().unwrap()));
    l.sqlite3_result_int64(ctx, v);
    l.sqlite3_result_subtype(ctx, 88);
}
fn win_sub_inv(l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]) {
    let arg = l.sqlite3_value_int64(args[0]);
    let s = l.sqlite3_aggregate_context(ctx.unwrap(), 8).unwrap();
    let v = i64::from_le_bytes(s[..8].try_into().unwrap()) - arg;
    s[..8].copy_from_slice(&v.to_le_bytes());
}

fn fn_dup_inspect(l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]) {
    let ctx = ctx.unwrap();
    let Some(dup) = l.sqlite3_value_dup(args[0]) else {
        l.sqlite3_result_text(ctx, Some(b"dup_null"));
        return;
    };
    let ty = l.sqlite3_value_type(dup);
    let sub = l.sqlite3_value_subtype(dup);
    let bytes = l.sqlite3_value_bytes(dup);
    let txt = match ty {
        Datatype::SQLITE_NULL => "NULL".to_string(),
        Datatype::SQLITE_INTEGER => l.sqlite3_value_int64(dup).to_string(),
        Datatype::SQLITE_FLOAT => format!("{:.3}", l.sqlite3_value_double(dup)),
        Datatype::SQLITE_BLOB => match l.sqlite3_value_blob(dup) {
            None => format!("blob({bytes}):empty"),
            Some(b) => format!("blob({bytes}):{}", hex(&b[..bytes as usize])),
        },
        Datatype::SQLITE_TEXT => l.sqlite3_value_text(dup).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default(),
        _ => "?".to_string(),
    };
    l.sqlite3_value_free(dup);
    let s = format!("ty={},sub={sub},b={bytes},v={txt}", ty.0);
    l.sqlite3_result_text(ctx, Some(s.as_bytes()));
}

fn fn_dup_isolate(l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]) {
    let (v0, v1) = (args[0], args[1]);
    let d0 = l.sqlite3_value_dup(v0).unwrap();
    let d1 = l.sqlite3_value_dup(v1).unwrap();
    let _ = l.sqlite3_value_text(v0);
    let d0_ty = l.sqlite3_value_type(d0).0;
    let d0_i = l.sqlite3_value_int64(d0);
    let d1_nt = l.sqlite3_value_numeric_type(d1).0;
    let v1_ty = l.sqlite3_value_type(v1).0;
    let d1_ty = l.sqlite3_value_type(d1).0;
    l.sqlite3_value_free(d0);
    l.sqlite3_value_free(d1);
    l.sqlite3_result_text(ctx.unwrap(), Some(format!("{d0_ty}:{d0_i}|{d1_nt}:{d1_ty}:{v1_ty}").as_bytes()));
}

fn fn_dup_after_conv(l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]) {
    let v = args[0];
    let _ = l.sqlite3_value_text(v);
    let d = l.sqlite3_value_dup(v).unwrap();
    let ty = l.sqlite3_value_type(d).0;
    let iv = l.sqlite3_value_int64(d);
    let tv = l.sqlite3_value_text(d).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
    l.sqlite3_value_free(d);
    l.sqlite3_result_text(ctx.unwrap(), Some(format!("{ty}:{iv}:{tv}").as_bytes()));
}

fn make_nc_module(log: Arc<Mutex<Vec<String>>>) -> sqlite3_module {
    let tables: Arc<Mutex<std::collections::HashMap<Handle<sqlite3_vtab>, BTreeMap<i64, (i64, i64)>>>> = Default::default();
    let cursors: Arc<Mutex<std::collections::HashMap<Handle<sqlite3_vtab_cursor>, (Handle<sqlite3_vtab>, Vec<i64>, usize)>>> = Default::default();

    let t_create = tables.clone();
    let t_dest = tables.clone();
    let t_filt = tables.clone();
    let t_col = tables.clone();
    let t_upd = tables;

    let c_open = cursors.clone();
    let c_close = cursors.clone();
    let c_filt = cursors.clone();
    let c_next = cursors.clone();
    let c_eof = cursors.clone();
    let c_col = cursors.clone();
    let c_rid = cursors;

    let log_col = log.clone();
    let log_upd = log;

    let create = move |l: &mut Library, db: Option<Handle<sqlite3>>, _args: &[Option<&CStr>], vt: &mut Option<Handle<sqlite3_vtab>>, _err: &mut Option<CString>| -> i32 {
        if let Err(e) = l.sqlite3_declare_vtab(db.unwrap(), c"CREATE TABLE x(a INT, b INT)") {
            return e.code;
        }
        let h = l.alloc_record::<sqlite3_vtab>().unwrap();
        let mut rows = BTreeMap::new();
        rows.insert(1, (10, 20));
        rows.insert(2, (30, 40));
        t_create.lock().unwrap().insert(h, rows);
        *vt = Some(h);
        SQLITE_OK
    };

    let destroy = move |l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| -> i32 {
        let h = vt.unwrap();
        t_dest.lock().unwrap().remove(&h);
        l.free_record(h);
        SQLITE_OK
    };

    let create_arc = Arc::new(create);
    let destroy_arc = Arc::new(destroy);

    sqlite3_module {
        iVersion: 1,
        xCreate: Some(create_arc.clone()),
        xConnect: Some(create_arc),
        xBestIndex: Some(Arc::new(|l: &mut Library, _vt: Option<Handle<sqlite3_vtab>>, info: Option<Handle<sqlite3_index_info>>| {
            let mut v = l.view_mut(info.unwrap());
            v.set_estimatedCost(10.0);
            v.set_estimatedRows(10);
            SQLITE_OK
        })),
        xDisconnect: Some(destroy_arc.clone()),
        xDestroy: Some(destroy_arc),
        xOpen: Some(Arc::new(move |l: &mut Library, vt: Option<Handle<sqlite3_vtab>>, cur: &mut Option<Handle<sqlite3_vtab_cursor>>| {
            let h = l.alloc_record::<sqlite3_vtab_cursor>().unwrap();
            c_open.lock().unwrap().insert(h, (vt.unwrap(), Vec::new(), 0));
            *cur = Some(h);
            SQLITE_OK
        })),
        xClose: Some(Arc::new(move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
            let h = cur.unwrap();
            c_close.lock().unwrap().remove(&h);
            l.free_record(h);
            SQLITE_OK
        })),
        xFilter: Some(Arc::new(move |_l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, _idx: i32, _s: Option<&CStr>, _a: &[Handle<sqlite3_value>]| {
            let h = cur.unwrap();
            let mut cg = c_filt.lock().unwrap();
            let entry = cg.get_mut(&h).unwrap();
            let tg = t_filt.lock().unwrap();
            entry.1 = tg[&entry.0].keys().copied().collect();
            entry.2 = 0;
            SQLITE_OK
        })),
        xNext: Some(Arc::new(move |_l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
            c_next.lock().unwrap().get_mut(&cur.unwrap()).unwrap().2 += 1;
            SQLITE_OK
        })),
        xEof: Some(Arc::new(move |_l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
            let cg = c_eof.lock().unwrap();
            let (_, keys, idx) = &cg[&cur.unwrap()];
            (*idx >= keys.len()) as i32
        })),
        xColumn: Some(Arc::new(move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, ctx: Option<Handle<sqlite3_context>>, col: i32| {
            let ctx = ctx.unwrap();
            let (vt, rid) = {
                let cg = c_col.lock().unwrap();
                let (vt, keys, idx) = &cg[&cur.unwrap()];
                (*vt, keys[*idx])
            };
            let nc = l.sqlite3_vtab_nochange(ctx);
            log_col.lock().unwrap().push(format!("col({rid},{col},nc={nc})"));
            if nc != 0 {
                return SQLITE_OK;
            }
            let (a, b) = t_col.lock().unwrap()[&vt][&rid];
            l.sqlite3_result_int64(ctx, if col == 0 { a } else { b });
            SQLITE_OK
        })),
        xRowid: Some(Arc::new(move |_l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, rowid: &mut i64| {
            let cg = c_rid.lock().unwrap();
            let (_, keys, idx) = &cg[&cur.unwrap()];
            *rowid = keys[*idx];
            SQLITE_OK
        })),
        xUpdate: Some(Arc::new(move |l: &mut Library, vt: Option<Handle<sqlite3_vtab>>, args: &[Handle<sqlite3_value>], rowid: &mut i64| {
            let vt = vt.unwrap();
            if args.len() > 1 && l.sqlite3_value_type(args[0]) == Datatype::SQLITE_INTEGER {
                let old_id = l.sqlite3_value_int64(args[0]);
                let new_id = l.sqlite3_value_int64(args[1]);
                let nc0 = l.sqlite3_value_nochange(args[2]);
                let nc1 = l.sqlite3_value_nochange(args[3]);
                log_upd.lock().unwrap().push(format!("upd({old_id}->{new_id},nc0={nc0},nc1={nc1})"));
                let mut tg = t_upd.lock().unwrap();
                let rows = tg.get_mut(&vt).unwrap();
                let cur = rows.remove(&old_id).unwrap();
                let a = if nc0 != 0 { cur.0 } else { l.sqlite3_value_int64(args[2]) };
                let b = if nc1 != 0 { cur.1 } else { l.sqlite3_value_int64(args[3]) };
                rows.insert(new_id, (a, b));
                *rowid = new_id;
            }
            SQLITE_OK
        })),
        ..Default::default()
    }
}

pub fn run(case: &str, _dir: &Path) -> Option<String> {
    if !CASES.contains(&case) {
        return None;
    }
    let mut l = Library::new();

    let out = match case {
        "val_subtype_with_and_without_flag" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(db, c"sub_make_y", 2, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_RESULT_SUBTYPE, Some(Box::new(fn_sub_make)), None, None).unwrap();
            l.sqlite3_create_function(db, c"sub_make_n", 2, FunctionFlags::SQLITE_UTF8, Some(Box::new(fn_sub_make)), None, None).unwrap();
            l.sqlite3_create_function(db, c"sub_read_y", 1, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_SUBTYPE, Some(Box::new(fn_sub_read)), None, None).unwrap();
            l.sqlite3_create_function(db, c"sub_read_n", 1, FunctionFlags::SQLITE_UTF8, Some(Box::new(fn_sub_read)), None, None).unwrap();
            let r = fmt_rows(query_strs(
                &mut l,
                db,
                "SELECT sub_read_y(sub_make_y('a', 42)), sub_read_y(sub_make_y('a', 4660)), sub_read_y(sub_make_n('a', 42)), sub_read_n(sub_make_y('a', 42))",
            ));
            let _ = l.sqlite3_close(db);
            r
        }
        "val_subtype_across_pass_through" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(db, c"sub_make", 2, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_RESULT_SUBTYPE, Some(Box::new(fn_sub_make)), None, None).unwrap();
            l.sqlite3_create_function(db, c"sub_pass", 1, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_SUBTYPE | FunctionFlags::SQLITE_RESULT_SUBTYPE, Some(Box::new(fn_sub_pass)), None, None).unwrap();
            l.sqlite3_create_function(db, c"sub_read", 1, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_SUBTYPE, Some(Box::new(fn_sub_read)), None, None).unwrap();
            let r = fmt_rows(query_strs(
                &mut l,
                db,
                "SELECT sub_read(sub_pass(sub_make('x', 74))), sub_read(sub_pass(json('{\"a\":1}'))), json_array(sub_pass(json('[1,2]')))",
            ));
            let _ = l.sqlite3_close(db);
            r
        }
        "val_subtype_agg_and_window" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(db, c"sub_read", 1, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_SUBTYPE, Some(Box::new(fn_sub_read)), None, None).unwrap();
            l.sqlite3_create_function(db, c"agg_sub", 1, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_RESULT_SUBTYPE, None, Some(Box::new(agg_sub_step)), Some(Box::new(agg_sub_final))).unwrap();
            l.sqlite3_create_window_function(db, c"win_sub", 1, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_RESULT_SUBTYPE, Some(Box::new(agg_sub_step)), Some(Box::new(agg_sub_final)), Some(Box::new(win_sub_val)), Some(Box::new(win_sub_inv))).unwrap();
            exec_ok(&mut l, db, "CREATE TABLE t(x); INSERT INTO t VALUES (1), (2), (3)");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT sub_read(agg_sub(x)) FROM t"));
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT sub_read(win_sub(x) OVER (ORDER BY x ROWS BETWEEN 1 PRECEDING AND CURRENT ROW)) FROM t"));
            let _ = l.sqlite3_close(db);
            format!("{r1}||{r2}")
        }
        "val_dup_and_free_types" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(db, c"dup_i", 1, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_SUBTYPE, Some(Box::new(fn_dup_inspect)), None, None).unwrap();
            l.sqlite3_create_function(db, c"sub_make", 2, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_RESULT_SUBTYPE, Some(Box::new(fn_sub_make)), None, None).unwrap();
            let r = fmt_rows(query_strs(
                &mut l,
                db,
                "SELECT dup_i(NULL), dup_i(-42), dup_i(3.25), dup_i('hi'), dup_i(x'00ab'), dup_i(zeroblob(3)), dup_i(sub_make('z', 55))",
            ));
            let _ = l.sqlite3_close(db);
            r
        }
        "val_dup_mutation_isolation" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(db, c"dup_iso", 2, FunctionFlags::SQLITE_UTF8, Some(Box::new(fn_dup_isolate)), None, None).unwrap();
            let r = fmt_rows(query_strs(&mut l, db, "SELECT dup_iso(123, '456')"));
            let _ = l.sqlite3_close(db);
            r
        }
        "val_frombind_cases" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(
                db,
                c"fb",
                1,
                FunctionFlags::SQLITE_UTF8,
                Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]| {
                    let fb = l.sqlite3_value_frombind(args[0]);
                    l.sqlite3_result_int(ctx.unwrap(), fb);
                })),
                None,
                None,
            ).unwrap();
            exec_ok(&mut l, db, "CREATE TABLE t(x TEXT)");
            let ins = l.sqlite3_prepare_v2(db, Some(b"INSERT INTO t VALUES (?1)")).unwrap().0.unwrap();
            l.sqlite3_bind_text(ins, 1, Some(b"row")).unwrap();
            assert_eq!(l.sqlite3_step(ins), Ok(Step::Done));
            l.sqlite3_finalize(ins).unwrap();
            let st = l.sqlite3_prepare_v2(db, Some(b"SELECT fb(?1), fb(:nm), fb('lit'), fb(123), fb(?1 || ''), fb(CAST(?1 AS TEXT)), fb(coalesce(?1, 'x')), fb((SELECT x FROM t)) FROM t")).unwrap().0.unwrap();
            l.sqlite3_bind_text(st, 1, Some(b"p1")).unwrap();
            l.sqlite3_bind_int(st, 2, 7).unwrap();
            assert_eq!(l.sqlite3_step(st), Ok(Step::Row));
            let mut vals = Vec::new();
            for i in 0..8 {
                vals.push(l.sqlite3_column_int(st, i).to_string());
            }
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            vals.join(",")
        }
        "val_numeric_type_cases" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(
                db,
                c"nt",
                1,
                FunctionFlags::SQLITE_UTF8,
                Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]| {
                    let v = args[0];
                    let before = l.sqlite3_value_type(v).0;
                    let nt = l.sqlite3_value_numeric_type(v).0;
                    let after = l.sqlite3_value_type(v).0;
                    l.sqlite3_result_text(ctx.unwrap(), Some(format!("{before}->{nt}({after})").as_bytes()));
                })),
                None,
                None,
            ).unwrap();
            let r = fmt_rows(query_strs(
                &mut l,
                db,
                "SELECT nt('123'), nt(' -45 '), nt('3.14'), nt('1e5'), nt('123abc'), nt(''), nt('007'), nt('9223372036854775807'), nt('9223372036854775808'), nt(x'313233'), nt(5), nt(2.5), nt(NULL)",
            ));
            let _ = l.sqlite3_close(db);
            r
        }
        "val_nochange_vtab" => {
            let db = open_mem(&mut l);
            let log = Arc::new(Mutex::new(Vec::new()));
            l.sqlite3_create_module_v2(db, c"nc_mod", make_nc_module(log.clone())).unwrap();
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE vt USING nc_mod");
            exec_ok(&mut l, db, "UPDATE vt SET b = 99 WHERE rowid = 1");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT rowid, a, b FROM vt ORDER BY rowid"));
            let _ = l.sqlite3_close(db);
            let joined = log.lock().unwrap().join(";");
            format!("{r}|log={joined}")
        }
        "str_basic_lifecycle" => {
            let s = l.sqlite3_str_new(None).unwrap();
            l.sqlite3_str_append(s, b"hello");
            l.sqlite3_str_appendchar(s, 2, b'!' as i8);
            l.sqlite3_str_appendall(s, c" world");
            let l1 = l.sqlite3_str_length(s);
            let v1 = l.sqlite3_str_value(s).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
            l.sqlite3_str_truncate(s, 7);
            let l2 = l.sqlite3_str_length(s);
            l.sqlite3_str_truncate(s, 100);
            let l3 = l.sqlite3_str_length(s);
            l.sqlite3_str_truncate(s, -5);
            let l4 = l.sqlite3_str_length(s);
            l.sqlite3_str_reset(s);
            let l5 = l.sqlite3_str_length(s);
            l.sqlite3_str_appendall(s, c"final");
            let ec = l.sqlite3_str_errcode(s);
            let fin_s = l.sqlite3_str_finish(s).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            format!("{l1}:{v1}|{l2}:{l3}:{l4}:{l5}|ec={ec}|fin={fin_s}")
        }
        "str_empty_and_free" => {
            let s1 = l.sqlite3_str_new(None).unwrap();
            let l1 = l.sqlite3_str_length(s1);
            let v1 = l.sqlite3_str_value(s1).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let ec1 = l.sqlite3_str_errcode(s1);
            let f1 = l.sqlite3_str_finish(s1).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let s2 = l.sqlite3_str_new(None).unwrap();
            l.sqlite3_str_appendall(s2, c"discard");
            l.sqlite3_str_free(s2);
            format!("{l1}:{v1}:{ec1}:{f1}")
        }
        "str_db_limit_toobig" => {
            let db = open_mem(&mut l);
            l.sqlite3_limit(db, Limit::SQLITE_LIMIT_LENGTH, 20);
            let eff = l.sqlite3_limit(db, Limit::SQLITE_LIMIT_LENGTH, -1);
            let s = l.sqlite3_str_new(Some(db)).unwrap();
            l.sqlite3_str_appendall(s, c"0123456789");
            let ec1 = l.sqlite3_str_errcode(s);
            let big = CString::new(vec![b'x'; eff as usize + 5]).unwrap();
            l.sqlite3_str_appendall(s, &big);
            let ec2 = l.sqlite3_str_errcode(s);
            let l2 = l.sqlite3_str_length(s);
            let v2 = l.sqlite3_str_value(s).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let f = l.sqlite3_str_finish(s).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let _ = l.sqlite3_close(db);
            format!("{ec1},{ec2},{l2},{v2},{f}")
        }
        "str_appendchar_edges" => {
            let s = l.sqlite3_str_new(None).unwrap();
            l.sqlite3_str_appendchar(s, 0, b'x' as i8);
            l.sqlite3_str_appendchar(s, -5, b'x' as i8);
            l.sqlite3_str_appendchar(s, 4, b'A' as i8);
            l.sqlite3_str_appendchar(s, 2, 0);
            l.sqlite3_str_appendchar(s, 2, b'B' as i8);
            let len = l.sqlite3_str_length(s);
            let val = l.sqlite3_str_value(s).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let f = l.sqlite3_str_finish(s).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            format!("{len}:{val}:{f}")
        }
        "str_appendf_and_vappendf" => {
            let s = l.sqlite3_str_new(None).unwrap();
            l.sqlite3_str_appendf(
                s,
                c"%d|%i|%u|%o|%x|%X|%lld|%llu|%c|%.3s|%*.*s|%-5d|%05d|%+d|% d|%#x|%#o|%%",
                &mut [
                    Arg::Int(-7),
                    Arg::Int(42),
                    Arg::Int(42),
                    Arg::Int(9),
                    Arg::Int(255),
                    Arg::Int(255),
                    Arg::Int(-(1i64 << 40)),
                    Arg::Uint64(1u64 << 50),
                    Arg::Int(b'Z' as i64),
                    Arg::Text(c"abcdef"),
                    Arg::Int(5),
                    Arg::Int(2),
                    Arg::Text(c"wxyz"),
                    Arg::Int(3),
                    Arg::Int(-3),
                    Arg::Int(3),
                    Arg::Int(3),
                    Arg::Int(255),
                    Arg::Int(8),
                ],
            );
            l.sqlite3_str_vappendf(s, c"|v=%p:%.2f", &mut [Arg::Ptr(None), Arg::Double(2.5)]);
            l.sqlite3_str_finish(s).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into())
        }
        "str_printf_sqlite_specific" => {
            let s = l.sqlite3_str_new(None).unwrap();
            l.sqlite3_str_appendf(
                s,
                c"%q|%q|%Q|%Q|%w|%w|%!f|%!g|%.*Q|%.*q|%.*w",
                &mut [
                    Arg::Ptr(None),
                    Arg::Text(c"it's"),
                    Arg::Ptr(None),
                    Arg::Text(c"a'b"),
                    Arg::Ptr(None),
                    Arg::Text(c"a\"b"),
                    Arg::Double(3.0),
                    Arg::Double(3.0),
                    Arg::Int(3),
                    Arg::Text(c"ab'cd"),
                    Arg::Int(3),
                    Arg::Text(c"ab'cd"),
                    Arg::Int(3),
                    Arg::Text(c"ab\"cd"),
                ],
            );
            l.sqlite3_str_finish(s).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into())
        }
        "snprintf_buffer_sizes" => {
            let mut res = Vec::new();
            for sz in [0usize, 1, 2, 5, 16] {
                if sz == 0 {
                    l.sqlite3_snprintf(None, c"hello-%d", &mut [Arg::Int(42)]);
                    res.push("0:ok".to_string());
                } else {
                    let mut buf = vec![0xAAu8; sz];
                    l.sqlite3_snprintf(Some(&mut buf), c"hello-%d", &mut [Arg::Int(42)]);
                    res.push(format!("{sz}:{}", hex(&buf)));
                }
            }
            res.join(";")
        }
        "vsnprintf_buffer_sizes" => {
            let mut res = Vec::new();
            for sz in [0usize, 1, 4, 12] {
                if sz == 0 {
                    l.sqlite3_vsnprintf(None, c"abc-%s", &mut [Arg::Text(c"12345")]);
                    res.push("0:ok".to_string());
                } else {
                    let mut buf = vec![0xBBu8; sz];
                    l.sqlite3_vsnprintf(Some(&mut buf), c"abc-%s", &mut [Arg::Text(c"12345")]);
                    res.push(format!("{sz}:{}", hex(&buf)));
                }
            }
            res.join(";")
        }
        "mprintf_and_vmprintf" => {
            let s1 = l.sqlite3_mprintf(
                c"%s|%.3s|%Q|%q|%w|%*d",
                &mut [
                    Arg::Ptr(None),
                    Arg::Ptr(None),
                    Arg::Ptr(None),
                    Arg::Text(c"x'y"),
                    Arg::Text(c"u\"v"),
                    Arg::Int(5000),
                    Arg::Int(7),
                ],
            ).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let s2 = l.sqlite3_vmprintf(
                c"vm=%d:%s",
                &mut [Arg::Int(-99), Arg::Text(c"ok")],
            ).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            format!("{}:len={}|{s2}", &s1[..30], s1.len())
        }
        "snprintf_float_edges" => {
            let mut buf = [0u8; 256];
            let vals = [0.0f64, -0.0, 1.0, 0.1, 1e-5, 1e16, f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
            let mut out = Vec::new();
            for v in vals {
                l.sqlite3_snprintf(
                    Some(&mut buf),
                    c"%f|%e|%g|%#g|%.0f|%.15g",
                    &mut [Arg::Double(v), Arg::Double(v), Arg::Double(v), Arg::Double(v), Arg::Double(v), Arg::Double(v)],
                );
                out.push(CStr::from_bytes_until_nul(&buf).unwrap().to_string_lossy().into_owned());
            }
            out.join(";")
        }
        "snprintf_int_edges" => {
            let mut buf = [0u8; 256];
            l.sqlite3_snprintf(
                Some(&mut buf),
                c"%d|%d|%d|%u|%lld|%lld|%llu|%05d|%.5d|%05.3d",
                &mut [
                    Arg::Int(0),
                    Arg::Int(i32::MIN as i64),
                    Arg::Int(i32::MAX as i64),
                    Arg::Int(u32::MAX as i64),
                    Arg::Int(i64::MIN),
                    Arg::Int(i64::MAX),
                    Arg::Uint64(u64::MAX),
                    Arg::Int(-42),
                    Arg::Int(-42),
                    Arg::Int(42),
                ],
            );
            CStr::from_bytes_until_nul(&buf).unwrap().to_string_lossy().into_owned()
        }
        "str_append_binary_nul" => {
            let s = l.sqlite3_str_new(None).unwrap();
            l.sqlite3_str_append(s, b"abc\0def");
            let l1 = l.sqlite3_str_length(s);
            l.sqlite3_str_truncate(s, 3);
            let l2 = l.sqlite3_str_length(s);
            let f = l.sqlite3_str_finish(s).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            format!("{l1}:{l2}:{f}")
        }
        "val_subtype_preserve_in_case_and_coalesce" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(db, c"sub_make", 2, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_RESULT_SUBTYPE, Some(Box::new(fn_sub_make)), None, None).unwrap();
            l.sqlite3_create_function(db, c"sub_read", 1, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_SUBTYPE, Some(Box::new(fn_sub_read)), None, None).unwrap();
            let r = fmt_rows(query_strs(
                &mut l,
                db,
                "SELECT sub_read(CASE WHEN 1 THEN sub_make('x', 99) END), sub_read(COALESCE(NULL, sub_make('x', 99))), sub_read(IIF(1, sub_make('x', 99), 'y'))",
            ));
            let _ = l.sqlite3_close(db);
            r
        }
        "val_subtype_stripped_by_table_and_cast" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(db, c"sub_make", 2, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_RESULT_SUBTYPE, Some(Box::new(fn_sub_make)), None, None).unwrap();
            l.sqlite3_create_function(db, c"sub_read", 1, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_SUBTYPE, Some(Box::new(fn_sub_read)), None, None).unwrap();
            exec_ok(&mut l, db, "CREATE TABLE t(v); INSERT INTO t VALUES (sub_make('123', 99))");
            let r = fmt_rows(query_strs(
                &mut l,
                db,
                "SELECT sub_read(v), sub_read(CAST(sub_make('123', 99) AS TEXT)), sub_read(+sub_make(123, 99)) FROM t",
            ));
            let _ = l.sqlite3_close(db);
            r
        }
        "val_frombind_in_subquery_and_cte" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(
                db,
                c"fb",
                1,
                FunctionFlags::SQLITE_UTF8,
                Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]| {
                    let fb = l.sqlite3_value_frombind(args[0]);
                    l.sqlite3_result_int(ctx.unwrap(), fb);
                })),
                None,
                None,
            ).unwrap();
            let st = l.sqlite3_prepare_v2(db, Some(b"WITH c AS (SELECT ?1 AS a) SELECT fb(a), (SELECT fb(?1)) FROM c")).unwrap().0.unwrap();
            l.sqlite3_bind_int(st, 1, 7).unwrap();
            assert_eq!(l.sqlite3_step(st), Ok(Step::Row));
            let a = l.sqlite3_column_int(st, 0);
            let b = l.sqlite3_column_int(st, 1);
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            format!("{a},{b}")
        }
        "val_dup_after_type_conversion" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(db, c"dac", 1, FunctionFlags::SQLITE_UTF8, Some(Box::new(fn_dup_after_conv)), None, None).unwrap();
            let r = fmt_rows(query_strs(&mut l, db, "SELECT dac(42), dac(3.5)"));
            let _ = l.sqlite3_close(db);
            r
        }
        "str_truncate_and_append_cycle" => {
            let s = l.sqlite3_str_new(None).unwrap();
            for i in 0..30 {
                l.sqlite3_str_appendf(s, c"[%040d]", &mut [Arg::Int(i)]);
                if i % 3 == 2 {
                    let cur = l.sqlite3_str_length(s);
                    l.sqlite3_str_truncate(s, cur / 2);
                }
            }
            let l1 = l.sqlite3_str_length(s);
            let f = l.sqlite3_str_finish(s).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            format!("{l1}:len={}:{}", f.len(), &f[..40.min(f.len())])
        }
        "snprintf_char_repeat_and_width" => {
            let mut buf = [0u8; 256];
            l.sqlite3_snprintf(
                Some(&mut buf),
                c"[%5c][%-5c][%*s][%.*s]",
                &mut [Arg::Int(b'A' as i64), Arg::Int(b'B' as i64), Arg::Int(-6), Arg::Text(c"hi"), Arg::Int(-1), Arg::Text(c"hello")],
            );
            CStr::from_bytes_until_nul(&buf).unwrap().to_string_lossy().into_owned()
        }
        "str_appendf_error_sticky" => {
            let db = open_mem(&mut l);
            l.sqlite3_limit(db, Limit::SQLITE_LIMIT_LENGTH, 10);
            let eff = l.sqlite3_limit(db, Limit::SQLITE_LIMIT_LENGTH, -1);
            let s = l.sqlite3_str_new(Some(db)).unwrap();
            let big = CString::new(vec![b'a'; eff as usize + 5]).unwrap();
            l.sqlite3_str_appendall(s, &big);
            let e1 = l.sqlite3_str_errcode(s);
            l.sqlite3_str_append(s, b"ok");
            let e2 = l.sqlite3_str_errcode(s);
            l.sqlite3_str_reset(s);
            let e3 = l.sqlite3_str_errcode(s);
            l.sqlite3_str_appendall(s, c"ok");
            let e4 = l.sqlite3_str_errcode(s);
            let l4 = l.sqlite3_str_length(s);
            l.sqlite3_str_free(s);
            let _ = l.sqlite3_close(db);
            format!("{e1},{e2},{e3},{e4},{l4}")
        }
        "val_subtype_json_integration" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(db, c"sub_make", 2, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_RESULT_SUBTYPE, Some(Box::new(fn_sub_make)), None, None).unwrap();
            l.sqlite3_create_function(db, c"sub_read", 1, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_SUBTYPE, Some(Box::new(fn_sub_read)), None, None).unwrap();
            let r = fmt_rows(query_strs(
                &mut l,
                db,
                "SELECT json_array(sub_make('{\"k\":1}', 74)), json_array(sub_make('{\"k\":1}', 0)), sub_read(json_object('x', 1))",
            ));
            let _ = l.sqlite3_close(db);
            r
        }
        "str_finish_empty_and_reset" => {
            let s1 = l.sqlite3_str_new(None).unwrap();
            let o1 = l.sqlite3_str_finish(s1).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());

            let s2 = l.sqlite3_str_new(None).unwrap();
            l.sqlite3_str_appendall(s2, c"abc");
            l.sqlite3_str_reset(s2);
            let o2 = l.sqlite3_str_finish(s2).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());

            let s3 = l.sqlite3_str_new(None).unwrap();
            l.sqlite3_str_appendall(s3, c"xyz");
            l.sqlite3_str_truncate(s3, 0);
            let o3 = l.sqlite3_str_finish(s3).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());

            format!("{o1}|{o2}|{o3}")
        }
        "snprintf_edge_verbs" => {
            let mut buf = [0u8; 256];
            l.sqlite3_snprintf(
                Some(&mut buf),
                c"%#.0o|%.0d|%+05d|%hhd|%p|%*.*s",
                &mut [
                    Arg::Int(0),
                    Arg::Int(0),
                    Arg::Int(7),
                    Arg::Int(300),
                    Arg::Ptr(None),
                    Arg::Int(6),
                    Arg::Int(2),
                    Arg::Text(c"abcd"),
                ],
            );
            CStr::from_bytes_until_nul(&buf).unwrap().to_string_lossy().into_owned()
        }
        "val_subtype_cte_view_union" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(db, c"sub_make", 2, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_RESULT_SUBTYPE, Some(Box::new(fn_sub_make)), None, None).unwrap();
            l.sqlite3_create_function(db, c"sub_read", 1, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_SUBTYPE, Some(Box::new(fn_sub_read)), None, None).unwrap();
            exec_ok(&mut l, db, "CREATE VIEW v AS SELECT sub_make('v', 55) AS x");
            let r = fmt_rows(query_strs(
                &mut l,
                db,
                "WITH c AS (SELECT sub_make('c', 33) AS x) SELECT sub_read((SELECT x FROM c)), sub_read((SELECT x FROM v)), (SELECT group_concat(sub_read(x)) FROM (SELECT sub_make('u1', 11) AS x UNION ALL SELECT sub_make('u2', 22)))",
            ));
            let _ = l.sqlite3_close(db);
            r
        }
        "val_dup_pointer_value" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(
                db,
                c"mkp",
                0,
                FunctionFlags::SQLITE_UTF8,
                Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>, _a: &[Handle<sqlite3_value>]| {
                    l.sqlite3_result_pointer(ctx.unwrap(), Some(Box::new(123i32)), c"myptr");
                })),
                None,
                None,
            ).unwrap();
            l.sqlite3_create_function(
                db,
                c"dupp",
                1,
                FunctionFlags::SQLITE_UTF8,
                Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]| {
                    let v = args[0];
                    let orig_some = l.sqlite3_value_pointer(v, c"myptr").is_some();
                    let dup = l.sqlite3_value_dup(v).unwrap();
                    let dup_ty = l.sqlite3_value_type(dup).0;
                    let dup_some = l.sqlite3_value_pointer(dup, c"myptr").is_some();
                    l.sqlite3_value_free(dup);
                    l.sqlite3_result_text(ctx.unwrap(), Some(format!("{orig_some},{dup_ty},{dup_some}").as_bytes()));
                })),
                None,
                None,
            ).unwrap();
            let r = fmt_rows(query_strs(&mut l, db, "SELECT dupp(mkp())"));
            let _ = l.sqlite3_close(db);
            r
        }
        "str_vappendf_vmprintf_vsnprintf_floats" => {
            let s = l.sqlite3_str_new(None).unwrap();
            l.sqlite3_str_vappendf(
                s,
                c"%d:%.2f:%g:%s",
                &mut [Arg::Int(7), Arg::Double(3.14159), Arg::Double(-0.00025), Arg::Text(c"ok")],
            );
            let o1 = l.sqlite3_str_finish(s).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();

            let o2 = l
                .sqlite3_vmprintf(c"%.3f|%e|%s", &mut [Arg::Double(-12.5), Arg::Double(1500.0), Arg::Text(c"xy")])
                .map(|c| c.to_string_lossy().into_owned())
                .unwrap_or_default();

            let mut buf = [0u8; 64];
            l.sqlite3_vsnprintf(Some(&mut buf), c"%+07.2f|%s", &mut [Arg::Double(4.5), Arg::Text(c"z")]);
            let o3 = CStr::from_bytes_until_nul(&buf).unwrap().to_string_lossy().into_owned();
            format!("{o1}||{o2}||{o3}")
        }
        _ => unreachable!(),
    };
    Some(out)
}
