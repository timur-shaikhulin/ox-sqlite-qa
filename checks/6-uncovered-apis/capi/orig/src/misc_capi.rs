use crate::c_ext::*;
use crate::util::*;
use libsqlite3_sys::*;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr::{null, null_mut};

pub const CASES: &[&str] = &[
    "preupdate_blobwrite_and_depth",
    "wal_hook_autocheckpoint_and_modes",
    "wal_checkpoint_non_wal_and_bad_db",
    "overload_function_placeholder",
    "last_insert_rowid_and_changes64",
    "errstr_extended_codes_and_error_offset",
    "stmt_isexplain_explain_busy_readonly",
    "column_metadata_names_and_value",
    "serialize_deserialize_readonly_and_resizeable",
    "carray_bind_and_v2_types",
    "backup_remaining_pagecount_steps",
    "snapshot_get_cmp_open_recover_free",
    "prepare_legacy_vs_v3_and_expired",
    "context_db_handle_and_aggregate_count",
    "result_str_copy_xfer_finish",
    "soft_heap_limit_and_status",
    "compileoption_and_threadsafe",
    "setlk_timeout_and_control",
];

struct PreLog {
    entries: Vec<String>,
}

unsafe extern "C" fn preupdate_cb(
    ctx: *mut c_void,
    db: *mut sqlite3,
    op: c_int,
    z_db: *const c_char,
    z_tbl: *const c_char,
    i_key1: i64,
    i_key2: i64,
) {
    let log = &mut *(ctx as *mut PreLog);
    let cnt = sqlite3_preupdate_count(db);
    let dep = sqlite3_preupdate_depth(db);
    let bw = sqlite3_preupdate_blobwrite(db);
    let mut old_s = Vec::new();
    let mut new_s = Vec::new();
    if op == SQLITE_UPDATE || op == SQLITE_DELETE {
        for i in 0..cnt {
            let mut v: *mut sqlite3_value = null_mut();
            let rc = sqlite3_preupdate_old(db, i, &mut v);
            old_s.push(if rc == SQLITE_OK { fmt_val(v) } else { format!("e{rc}") });
        }
    }
    if op == SQLITE_UPDATE || op == SQLITE_INSERT {
        for i in 0..cnt {
            let mut v: *mut sqlite3_value = null_mut();
            let rc = sqlite3_preupdate_new(db, i, &mut v);
            new_s.push(if rc == SQLITE_OK { fmt_val(v) } else { format!("e{rc}") });
        }
    }
    log.entries.push(format!(
        "op={op} {}.{} k=({i_key1},{i_key2}) cnt={cnt} dep={dep} bw={bw} old=[{}] new=[{}]",
        cstr_opt(z_db).unwrap_or_default(),
        cstr_opt(z_tbl).unwrap_or_default(),
        old_s.join(","),
        new_s.join(",")
    ));
}

struct WalLog {
    calls: Vec<String>,
}

unsafe extern "C" fn wal_cb(ctx: *mut c_void, _db: *mut sqlite3, z_db: *const c_char, n_pages: c_int) -> c_int {
    let log = &mut *(ctx as *mut WalLog);
    log.calls.push(format!("{}:{n_pages}", cstr_opt(z_db).unwrap_or_default()));
    SQLITE_OK
}

unsafe extern "C" fn drop_flag_cb(p: *mut c_void) {
    let flag = &mut *(p as *mut bool);
    *flag = true;
}

unsafe extern "C" fn scalar_ctx_db(ctx: *mut sqlite3_context, _n: c_int, _args: *mut *mut sqlite3_value) {
    let db = sqlite3_context_db_handle(ctx);
    let changes = sqlite3_changes64(db);
    sqlite3_result_int64(ctx, changes);
}

unsafe extern "C" fn agg_step(ctx: *mut sqlite3_context, _n: c_int, _args: *mut *mut sqlite3_value) {
    let cnt = sqlite3_aggregate_count(ctx);
    let p = sqlite3_aggregate_context(ctx, 8).cast::<i64>();
    if !p.is_null() {
        *p = cnt as i64;
    }
}

unsafe extern "C" fn agg_final(ctx: *mut sqlite3_context) {
    let cnt = sqlite3_aggregate_count(ctx);
    let p = sqlite3_aggregate_context(ctx, 0).cast::<i64>();
    let last = if p.is_null() { -1 } else { *p };
    sqlite3_result_int64(ctx, (cnt as i64) * 100 + last);
}

unsafe extern "C" fn fn_result_str(ctx: *mut sqlite3_context, n: c_int, args: *mut *mut sqlite3_value) {
    if n < 1 {
        return;
    }
    let mode = sqlite3_value_int(*args);
    let db = sqlite3_context_db_handle(ctx);
    let s = sqlite3_str_new(db);
    sqlite3_str_appendall(s, c"abc_".as_ptr());
    sqlite3_str_appendall(s, c"xyz".as_ptr());
    sqlite3_result_str(ctx, s, mode);
    if mode != SQLITE_FINISH {
        let p = sqlite3_str_finish(s);
        if !p.is_null() {
            sqlite3_free(p.cast());
        }
    }
}

pub fn run(case: &str, dir: &Path) -> Option<String> {
    unsafe { run_inner(case, dir) }
}

unsafe fn run_inner(case: &str, dir: &Path) -> Option<String> {
    let out = match case {
        "preupdate_blobwrite_and_depth" => {
            let db = open_mem();
            exec_ok(
                db,
                "CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);
                 CREATE TABLE t1(id INTEGER PRIMARY KEY, x INT);
                 CREATE TABLE t2(id INTEGER PRIMARY KEY, x INT);
                 CREATE TRIGGER tr1 AFTER INSERT ON t1 BEGIN INSERT INTO t2 VALUES(new.id, new.x+1); END;
                 CREATE TRIGGER tr2 AFTER INSERT ON t2 BEGIN UPDATE t SET b = x'11223344' WHERE id = 1; END;
                 INSERT INTO t VALUES(1, zeroblob(4));",
            );
            let mut log = PreLog { entries: Vec::new() };
            sqlite3_preupdate_hook(db, Some(preupdate_cb), (&mut log as *mut PreLog).cast());

            // depth 0 -> 1 -> 2
            exec_ok(db, "INSERT INTO t1 VALUES(10, 5);");
            // regular DELETE -> blobwrite == -1
            exec_ok(db, "DELETE FROM t1 WHERE id=10;");
            // incremental blob write -> blobwrite == 1
            let mut blob: *mut sqlite3_blob = null_mut();
            assert_eq!(sqlite3_blob_open(db, c"main".as_ptr(), c"t".as_ptr(), c"b".as_ptr(), 1, 1, &mut blob), SQLITE_OK);
            let data = [0xaa_u8, 0xbb];
            assert_eq!(sqlite3_blob_write(blob, data.as_ptr().cast(), 2, 1), SQLITE_OK);
            assert_eq!(sqlite3_blob_close(blob), SQLITE_OK);

            sqlite3_preupdate_hook(db, None, null_mut());
            sqlite3_close(db);
            log.entries.join(" | ")
        }
        "wal_hook_autocheckpoint_and_modes" => {
            let path = CString::new(dir.join("wal.db").to_string_lossy().as_ref()).unwrap();
            let mut db: *mut sqlite3 = null_mut();
            assert_eq!(sqlite3_open(path.as_ptr(), &mut db), SQLITE_OK);
            exec_ok(db, "PRAGMA journal_mode=WAL; CREATE TABLE t(id INTEGER PRIMARY KEY, v BLOB);");

            let mut wlog = WalLog { calls: Vec::new() };
            sqlite3_wal_hook(db, Some(wal_cb), (&mut wlog as *mut WalLog).cast());
            exec_ok(db, "INSERT INTO t VALUES(1, zeroblob(2000));");
            exec_ok(db, "INSERT INTO t VALUES(2, zeroblob(2000));");

            let (mut l0, mut c0) = (-99, -99);
            let rc_noop = sqlite3_wal_checkpoint_v2(db, c"main".as_ptr(), SQLITE_CHECKPOINT_NOOP, &mut l0, &mut c0);
            let rc_pas = sqlite3_wal_checkpoint(db, c"main".as_ptr());
            let (mut l1, mut c1) = (-99, -99);
            let rc_full = sqlite3_wal_checkpoint_v2(db, c"main".as_ptr(), SQLITE_CHECKPOINT_FULL, &mut l1, &mut c1);
            let (mut l2, mut c2) = (-99, -99);
            let rc_rst = sqlite3_wal_checkpoint_v2(db, c"main".as_ptr(), SQLITE_CHECKPOINT_RESTART, &mut l2, &mut c2);
            exec_ok(db, "INSERT INTO t VALUES(3, zeroblob(2000));");
            let (mut l3, mut c3) = (-99, -99);
            let rc_tr = sqlite3_wal_checkpoint_v2(db, c"main".as_ptr(), SQLITE_CHECKPOINT_TRUNCATE, &mut l3, &mut c3);

            // autocheckpoint overwrites wal_hook
            let rc_auto = sqlite3_wal_autocheckpoint(db, 2);
            exec_ok(db, "INSERT INTO t VALUES(4, zeroblob(2000)); INSERT INTO t VALUES(5, zeroblob(2000));");
            let (mut l4, mut c4) = (-99, -99);
            let rc_noop2 = sqlite3_wal_checkpoint_v2(db, c"main".as_ptr(), SQLITE_CHECKPOINT_NOOP, &mut l4, &mut c4);

            sqlite3_close(db);
            format!(
                "hooks={} noop={rc_noop}({},{}) pas={rc_pas} full={rc_full}({},{}) rst={rc_rst}({},{}) tr={rc_tr}({l3},{c3}) auto={rc_auto} after={rc_noop2}({},{})",
                wlog.calls.len() >= 2,
                l0 > 0,
                c0 == 0,
                l1 > 0,
                c1 == l1,
                l2 > 0,
                c2 == l2,
                l4 >= 0,
                c4 >= 0
            )
        }
        "wal_checkpoint_non_wal_and_bad_db" => {
            let path = CString::new(dir.join("nowal.db").to_string_lossy().as_ref()).unwrap();
            let mut db: *mut sqlite3 = null_mut();
            assert_eq!(sqlite3_open(path.as_ptr(), &mut db), SQLITE_OK);
            exec_ok(db, "CREATE TABLE t(x); INSERT INTO t VALUES(1);");
            let (mut l0, mut c0) = (99, 99);
            let rc_nonwal = sqlite3_wal_checkpoint_v2(db, c"main".as_ptr(), SQLITE_CHECKPOINT_PASSIVE, &mut l0, &mut c0);
            let (mut l1, mut c1) = (99, 99);
            let rc_baddb = sqlite3_wal_checkpoint_v2(db, c"nope".as_ptr(), SQLITE_CHECKPOINT_PASSIVE, &mut l1, &mut c1);
            let rc_pas_bad = sqlite3_wal_checkpoint(db, c"nope".as_ptr());
            let rc_flush = sqlite3_db_cacheflush(db);
            sqlite3_close(db);
            format!("nonwal={rc_nonwal}({l0},{c0}) baddb={rc_baddb} pas_bad={rc_pas_bad} flush={rc_flush}")
        }
        "overload_function_placeholder" => {
            let db = open_mem();
            let rc1 = sqlite3_overload_function(db, c"my_vtab_fn".as_ptr(), 1);
            let rc2 = sqlite3_overload_function(db, c"my_vtab_fn".as_ptr(), 1);
            let q1 = fmt_rows(query_strs(db, "SELECT my_vtab_fn(1)"));
            let rc_bad_arg = sqlite3_overload_function(db, c"my_vtab_fn".as_ptr(), -2);
            sqlite3_close(db);
            format!("rc1={rc1} rc2={rc2} q1={q1} bad={rc_bad_arg}")
        }
        "last_insert_rowid_and_changes64" => {
            let db = open_mem();
            exec_ok(
                db,
                "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT);
                 CREATE TABLE log(x INT);
                 CREATE TRIGGER tr AFTER INSERT ON t BEGIN INSERT INTO log VALUES(new.id),(new.id+1); END;",
            );
            sqlite3_set_last_insert_rowid(db, 123_456_789_0123);
            let r0 = sqlite3_last_insert_rowid(db);
            exec_ok(db, "INSERT INTO t VALUES(10, 1),(20, 2),(30, 3);");
            let r1 = sqlite3_last_insert_rowid(db);
            let ch1 = sqlite3_changes64(db);
            let tot1 = sqlite3_total_changes64(db);
            exec_ok(db, "SELECT * FROM t;");
            let ch2 = sqlite3_changes64(db);
            let tot2 = sqlite3_total_changes64(db);
            sqlite3_close(db);
            format!("r={r0},{r1} ch={ch1},{ch2} tot={tot1},{tot2}")
        }
        "errstr_extended_codes_and_error_offset" => {
            let db = open_mem();
            exec_ok(db, "CREATE TABLE t(id INTEGER PRIMARY KEY); INSERT INTO t VALUES(1);");
            let s_ok = cstr_opt(sqlite3_errstr(SQLITE_OK));
            let s_const = cstr_opt(sqlite3_errstr(SQLITE_CONSTRAINT_PRIMARYKEY));
            let s_unk = cstr_opt(sqlite3_errstr(999999));

            assert_eq!(sqlite3_extended_result_codes(db, 0), SQLITE_OK);
            let e0 = exec_res(db, "INSERT INTO t VALUES(1);").unwrap_err();
            assert_eq!(sqlite3_extended_result_codes(db, 1), SQLITE_OK);
            let e1 = exec_res(db, "INSERT INTO t VALUES(1);").unwrap_err();

            let mut offs = Vec::new();
            for sql in [
                "SELECT * FROM",
                "SELECT 'αβγ', FROM t",
                "SELECT 1;\n  SELECT * FROM nonexistent_table",
                "SELECT 1 + * 2",
            ] {
                let csql = CString::new(sql).unwrap();
                let mut st = null_mut();
                let rc = sqlite3_prepare_v2(db, csql.as_ptr(), -1, &mut st, null_mut());
                let off = sqlite3_error_offset(db);
                if !st.is_null() { sqlite3_finalize(st); }
                offs.push(format!("{rc}:{off}"));
            }
            let syserr = sqlite3_system_errno(db);
            sqlite3_close(db);
            format!("str=({s_ok:?},{s_const:?},{s_unk:?}) e0={e0} e1={e1} offs={offs:?} syserr={syserr}")
        }
        "stmt_isexplain_explain_busy_readonly" => {
            let db = open_mem();
            exec_ok(db, "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT); INSERT INTO t VALUES(1,10),(2,20);");
            let mut results = Vec::new();
            for sql in [
                "SELECT id FROM t ORDER BY id",
                "EXPLAIN SELECT id FROM t",
                "EXPLAIN QUERY PLAN SELECT id FROM t",
                "INSERT INTO t VALUES(3,30)",
                "PRAGMA user_version",
            ] {
                let csql = CString::new(sql).unwrap();
                let mut st = null_mut();
                assert_eq!(sqlite3_prepare_v2(db, csql.as_ptr(), -1, &mut st, null_mut()), SQLITE_OK);
                let is_exp = sqlite3_stmt_isexplain(st);
                let ro = sqlite3_stmt_readonly(st);
                let b0 = sqlite3_stmt_busy(st);
                let s1 = sqlite3_step(st);
                let b1 = sqlite3_stmt_busy(st);
                let _ = sqlite3_reset(st);
                let b2 = sqlite3_stmt_busy(st);
                let rc_exp = if is_exp == 0 && ro == 1 {
                    let rc_e = sqlite3_stmt_explain(st, 2);
                    let after = sqlite3_stmt_isexplain(st);
                    format!("exp=({rc_e},{after})")
                } else {
                    "na".to_string()
                };
                sqlite3_finalize(st);
                results.push(format!("is={is_exp}:ro={ro}:busy={b0},{b1},{b2}:s1={s1}:{rc_exp}"));
            }
            sqlite3_close(db);
            results.join(" | ")
        }
        "column_metadata_names_and_value" => {
            let db = open_mem();
            exec_ok(db, "ATTACH ':memory:' AS aux; CREATE TABLE main.t(a INT, b TEXT); CREATE TABLE aux.u(c REAL);
                INSERT INTO main.t VALUES(42, 'hi'); INSERT INTO aux.u VALUES(3.5);");
            let mut st = null_mut();
            assert_eq!(sqlite3_prepare_v2(db, c"SELECT t.a AS alias_a, u.c, t.a + 1 FROM main.t, aux.u".as_ptr(), -1, &mut st, null_mut()), SQLITE_OK);
            let mut meta = Vec::new();
            for i in 0..3 {
                meta.push(format!(
                    "{:?}/{:?}/{:?}",
                    cstr_opt(sqlite3_column_database_name(st, i)),
                    cstr_opt(sqlite3_column_table_name(st, i)),
                    cstr_opt(sqlite3_column_origin_name(st, i))
                ));
            }
            assert_eq!(sqlite3_step(st), SQLITE_ROW);
            let mut vals = Vec::new();
            for i in 0..3 {
                let v = sqlite3_column_value(st, i);
                vals.push(fmt_val(v));
            }
            sqlite3_finalize(st);
            sqlite3_close(db);
            format!("meta={meta:?} vals={vals:?}")
        }
        "serialize_deserialize_readonly_and_resizeable" => {
            let db1 = open_mem();
            exec_ok(db1, "CREATE TABLE t(id INTEGER PRIMARY KEY, s TEXT); INSERT INTO t VALUES(1,'one');");
            let mut sz1: i64 = 0;
            let p1 = sqlite3_serialize(db1, c"main".as_ptr(), &mut sz1, 0);
            assert!(!p1.is_null());
            let mut bytes1 = std::slice::from_raw_parts(p1, sz1 as usize).to_vec();
            sqlite3_free(p1.cast());

            let mut sz_nc: i64 = 0;
            let p_nc = sqlite3_serialize(db1, c"main".as_ptr(), &mut sz_nc, SQLITE_SERIALIZE_NOCOPY);
            let nc_eq = if p_nc.is_null() {
                false
            } else {
                std::slice::from_raw_parts(p_nc, sz_nc as usize) == bytes1.as_slice()
            };
            sqlite3_close(db1);

            // READONLY deserialize
            let db_ro = open_mem();
            let buf_ro = sqlite3_malloc64(bytes1.len() as u64).cast::<u8>();
            std::ptr::copy_nonoverlapping(bytes1.as_ptr(), buf_ro, bytes1.len());
            let rc_des_ro = sqlite3_deserialize(
                db_ro,
                c"main".as_ptr(),
                buf_ro,
                bytes1.len() as i64,
                bytes1.len() as i64,
                SQLITE_DESERIALIZE_FREEONCLOSE | SQLITE_DESERIALIZE_READONLY,
            );
            let q_ro = fmt_rows(query_strs(db_ro, "SELECT id, s FROM t"));
            let w_ro = exec_res(db_ro, "INSERT INTO t VALUES(2,'two')").unwrap_err();
            sqlite3_close(db_ro);

            // RESIZEABLE deserialize: grow from small DB to > 20 pages
            let db_rw = open_mem();
            let buf_rw = sqlite3_malloc64(bytes1.len() as u64).cast::<u8>();
            std::ptr::copy_nonoverlapping(bytes1.as_ptr(), buf_rw, bytes1.len());
            let rc_des_rw = sqlite3_deserialize(
                db_rw,
                c"main".as_ptr(),
                buf_rw,
                bytes1.len() as i64,
                bytes1.len() as i64,
                SQLITE_DESERIALIZE_FREEONCLOSE | SQLITE_DESERIALIZE_RESIZEABLE,
            );
            exec_ok(db_rw, "WITH RECURSIVE c(i) AS (SELECT 2 UNION ALL SELECT i+1 FROM c WHERE i<200)
                INSERT INTO t SELECT i, printf('x_%04d_%0200d', i, i) FROM c;");
            let mut sz2: i64 = 0;
            let p2 = sqlite3_serialize(db_rw, c"main".as_ptr(), &mut sz2, 0);
            let bytes2 = std::slice::from_raw_parts(p2, sz2 as usize).to_vec();
            sqlite3_free(p2.cast());
            let cnt = fmt_rows(query_strs(db_rw, "SELECT count(*) FROM t"));
            sqlite3_close(db_rw);
            bytes1.clear();
            format!("nc_eq={nc_eq} ro=({rc_des_ro},{q_ro},{w_ro}) rw=({rc_des_rw},{cnt},grew={})", bytes2.len() > sz1 as usize)
        }
        "carray_bind_and_v2_types" => {
            let db = open_mem();
            let mut st1 = null_mut();
            assert_eq!(sqlite3_prepare_v2(db, c"SELECT value FROM carray(?1) ORDER BY value".as_ptr(), -1, &mut st1, null_mut()), SQLITE_OK);
            let mut ints32 = [30i32, 10, 20];
            let rc1 = sqlite3_carray_bind(st1, 1, ints32.as_mut_ptr().cast(), 3, SQLITE_CARRAY_INT32, -1);
            let mut r1 = Vec::new();
            while sqlite3_step(st1) == SQLITE_ROW {
                r1.push(sqlite3_column_int64(st1, 0));
            }
            sqlite3_finalize(st1);

            let mut dropped = false;
            let mut st2 = null_mut();
            assert_eq!(sqlite3_prepare_v2(db, c"SELECT value FROM carray(?1)".as_ptr(), -1, &mut st2, null_mut()), SQLITE_OK);
            let mut ints64 = [100i64, 200, -5];
            let rc2 = sqlite3_carray_bind_v2(
                st2,
                1,
                ints64.as_mut_ptr().cast(),
                3,
                SQLITE_CARRAY_INT64,
                Some(drop_flag_cb),
                (&mut dropped as *mut bool).cast(),
            );
            let mut r2 = Vec::new();
            while sqlite3_step(st2) == SQLITE_ROW {
                r2.push(sqlite3_column_int64(st2, 0));
            }
            sqlite3_finalize(st2);

            let mut st3 = null_mut();
            assert_eq!(sqlite3_prepare_v2(db, c"SELECT value FROM carray(?1)".as_ptr(), -1, &mut st3, null_mut()), SQLITE_OK);
            let mut dbls = [1.5f64, 2.25];
            let rc3 = sqlite3_carray_bind_v2(st3, 1, dbls.as_mut_ptr().cast(), 2, SQLITE_CARRAY_DOUBLE, None, null_mut());
            let mut r3 = Vec::new();
            while sqlite3_step(st3) == SQLITE_ROW {
                r3.push(format!("{:.2}", sqlite3_column_double(st3, 0)));
            }
            sqlite3_finalize(st3);
            sqlite3_close(db);
            format!("rc={rc1},{rc2},{rc3} dropped={dropped} r1={r1:?} r2={r2:?} r3={r3:?}")
        }
        "backup_remaining_pagecount_steps" => {
            let src = open_mem();
            let dst = open_mem();
            exec_ok(src, "CREATE TABLE t(id INTEGER PRIMARY KEY, x BLOB);
                WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<30)
                INSERT INTO t SELECT i, zeroblob(3000) FROM c;");
            let bk = sqlite3_backup_init(dst, c"main".as_ptr(), src, c"main".as_ptr());
            assert!(!bk.is_null());
            let mut steps = Vec::new();
            loop {
                let rc = sqlite3_backup_step(bk, 2);
                let rem = sqlite3_backup_remaining(bk);
                let pc = sqlite3_backup_pagecount(bk);
                steps.push(format!("{rc}:{rem}/{pc}"));
                if rc != SQLITE_OK {
                    break;
                }
            }
            let fin = sqlite3_backup_finish(bk);
            let cnt = fmt_rows(query_strs(dst, "SELECT count(*) FROM t"));
            sqlite3_close(src);
            sqlite3_close(dst);
            format!("fin={fin} cnt={cnt} steps=[{}]", steps.join(","))
        }
        "snapshot_get_cmp_open_recover_free" => {
            let path = CString::new(dir.join("snap.db").to_string_lossy().as_ref()).unwrap();
            let mut db1: *mut sqlite3 = null_mut();
            let mut db2: *mut sqlite3 = null_mut();
            assert_eq!(sqlite3_open(path.as_ptr(), &mut db1), SQLITE_OK);
            exec_ok(db1, "PRAGMA journal_mode=WAL; CREATE TABLE t(v INT); INSERT INTO t VALUES(1);");

            assert_eq!(sqlite3_open(path.as_ptr(), &mut db2), SQLITE_OK);
            exec_ok(db2, "PRAGMA application_id;");
            exec_ok(db2, "BEGIN;");
            let mut s1: *mut sqlite3_snapshot = null_mut();
            let rc_g1 = sqlite3_snapshot_get(db2, c"main".as_ptr(), &mut s1);
            exec_ok(db2, "COMMIT;");

            exec_ok(db1, "INSERT INTO t VALUES(2);");
            exec_ok(db2, "BEGIN;");
            let mut s2: *mut sqlite3_snapshot = null_mut();
            let rc_g2 = sqlite3_snapshot_get(db2, c"main".as_ptr(), &mut s2);
            exec_ok(db2, "COMMIT;");

            let cmp_12 = sqlite3_snapshot_cmp(s1, s2).signum();
            let cmp_11 = sqlite3_snapshot_cmp(s1, s1);
            let cmp_21 = sqlite3_snapshot_cmp(s2, s1).signum();

            exec_ok(db2, "BEGIN;");
            let rc_open1 = sqlite3_snapshot_open(db2, c"main".as_ptr(), s1);
            let q_s1 = fmt_rows(query_strs(db2, "SELECT v FROM t ORDER BY v"));
            exec_ok(db2, "COMMIT;");

            exec_ok(db2, "BEGIN;");
            let rc_open2 = sqlite3_snapshot_open(db2, c"main".as_ptr(), s2);
            let q_s2 = fmt_rows(query_strs(db2, "SELECT v FROM t ORDER BY v"));
            exec_ok(db2, "COMMIT;");

            sqlite3_snapshot_free(s1);
            sqlite3_snapshot_free(s2);
            sqlite3_close(db2);
            sqlite3_close(db1);

            // Reopen and call snapshot_recover
            let mut db3: *mut sqlite3 = null_mut();
            assert_eq!(sqlite3_open(path.as_ptr(), &mut db3), SQLITE_OK);
            let rc_rec = sqlite3_snapshot_recover(db3, c"main".as_ptr());
            sqlite3_close(db3);
            format!("get={rc_g1},{rc_g2} cmp={cmp_12},{cmp_11},{cmp_21} open={rc_open1}({q_s1}),{rc_open2}({q_s2}) rec={rc_rec}")
        }
        "prepare_legacy_vs_v3_and_expired" => {
            let db = open_mem();
            exec_ok(db, "CREATE TABLE t(id INTEGER PRIMARY KEY); INSERT INTO t VALUES(1);");
            let mut st_leg = null_mut();
            let mut tail: *const c_char = null();
            let rc_p1 = sqlite3_prepare(db, c"INSERT INTO t VALUES(1); SELECT 2".as_ptr(), -1, &mut st_leg, &mut tail);
            let exp0 = sqlite3_expired(st_leg);
            let step_leg = sqlite3_step(st_leg);
            let rst_leg = sqlite3_reset(st_leg);
            let tail_s = cstr_opt(tail);
            sqlite3_finalize(st_leg);

            let mut st_v3 = null_mut();
            let mut tail3: *const c_char = null();
            let rc_p3 = sqlite3_prepare_v3(
                db,
                c"SELECT id FROM t; SELECT 9".as_ptr(),
                -1,
                SQLITE_PREPARE_PERSISTENT | SQLITE_PREPARE_NORMALIZE,
                &mut st_v3,
                &mut tail3,
            );
            let exp1 = sqlite3_expired(st_v3);
            sqlite3_finalize(st_v3);

            // NO_VTAB flag rejects pragma_pragma_list / virtual table
            let mut st_nv = null_mut();
            let rc_nv = sqlite3_prepare_v3(db, c"SELECT * FROM sqlite_dbpage".as_ptr(), -1, SQLITE_PREPARE_NO_VTAB, &mut st_nv, null_mut());
            if !st_nv.is_null() { sqlite3_finalize(st_nv); }
            sqlite3_close(db);
            format!("leg=({rc_p1},{exp0},{step_leg},{rst_leg},{tail_s:?}) v3=({rc_p3},{exp1},{:?}) nv={rc_nv}", cstr_opt(tail3))
        }
        "context_db_handle_and_aggregate_count" => {
            let db = open_mem();
            exec_ok(db, "CREATE TABLE t(x INT); INSERT INTO t VALUES(1),(2),(3);");
            assert_eq!(
                sqlite3_create_function(db, c"ctx_chg".as_ptr(), 0, SQLITE_UTF8, null_mut(), Some(scalar_ctx_db), None, None),
                SQLITE_OK
            );
            assert_eq!(
                sqlite3_create_function(db, c"my_cnt".as_ptr(), 1, SQLITE_UTF8, null_mut(), None, Some(agg_step), Some(agg_final)),
                SQLITE_OK
            );
            let mut st = null_mut();
            assert_eq!(sqlite3_prepare_v2(db, c"SELECT ctx_chg(), my_cnt(x) FROM t".as_ptr(), -1, &mut st, null_mut()), SQLITE_OK);
            let same_db = sqlite3_db_handle(st) == db;
            assert_eq!(sqlite3_step(st), SQLITE_ROW);
            let c0 = sqlite3_column_int64(st, 0);
            let c1 = sqlite3_column_int64(st, 1);
            sqlite3_finalize(st);
            sqlite3_close(db);
            format!("same_db={same_db} c0={c0} c1={c1}")
        }
        "result_str_copy_xfer_finish" => {
            let db = open_mem();
            assert_eq!(
                sqlite3_create_function(db, c"rstr".as_ptr(), 1, SQLITE_UTF8, null_mut(), Some(fn_result_str), None, None),
                SQLITE_OK
            );
            let rows = fmt_rows(query_strs(db, &format!("SELECT rstr({SQLITE_COPY}), rstr({SQLITE_XFER}), rstr({SQLITE_FINISH})")));
            sqlite3_close(db);
            rows
        }
        "soft_heap_limit_and_status" => {
            sqlite3_soft_heap_limit(1_000_000);
            let q1 = sqlite3_soft_heap_limit64(-1);
            sqlite3_soft_heap_limit(0);
            let q2 = sqlite3_soft_heap_limit64(-1);
            let mut cur: c_int = 0;
            let mut hw: c_int = 0;
            let rc1 = sqlite3_status(SQLITE_STATUS_MEMORY_USED, &mut cur, &mut hw, 0);
            let p = sqlite3_malloc64(100_000);
            let mut cur2: c_int = 0;
            let mut hw2: c_int = 0;
            let rc2 = sqlite3_status(SQLITE_STATUS_MEMORY_USED, &mut cur2, &mut hw2, 1);
            sqlite3_free(p);
            format!("soft=({q1},{q2}) st=({rc1},{rc2}) hw_ok={} inc_ok={}", hw >= cur, hw2 >= hw && cur2 > cur)
        }
        "compileoption_and_threadsafe" => {
            let ts = sqlite3_threadsafe();
            let mut opts = Vec::new();
            let mut i = 0;
            loop {
                let p = sqlite3_compileoption_get(i);
                if p.is_null() {
                    break;
                }
                let s = cstr_opt(p).unwrap_or_default();
                if !s.starts_with("COMPILER=") {
                    opts.push(s);
                }
                i += 1;
            }
            opts.sort();
            format!("ts={ts} has_session={} has_preupdate={} opts={opts:?}", opts.iter().any(|s| s == "ENABLE_SESSION"), opts.iter().any(|s| s == "ENABLE_PREUPDATE_HOOK"))
        }
        "setlk_timeout_and_control" => {
            let db = open_mem();
            let rc1 = sqlite3_setlk_timeout(db, 100, SQLITE_SETLK_BLOCK_ON_CONNECT);
            let rc2 = sqlite3_setlk_timeout(db, 0, 0);
            let rc3 = sqlite3_setlk_timeout(db, 50, 9999);
            let ver = cstr_opt(sqlite3_libversion());
            sqlite3_close(db);
            format!("rc={rc1},{rc2},{rc3} ver={ver:?}")
        }
        _ => return None,
    };
    Some(out)
}
