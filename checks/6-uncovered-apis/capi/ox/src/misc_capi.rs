use crate::util::*;
use ox_sqlite::*;
use std::ffi::CString;
use std::path::Path;
use std::sync::{Arc, Mutex};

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

struct DropFlag(Arc<Mutex<bool>>);
impl Drop for DropFlag {
    fn drop(&mut self) {
        *self.0.lock().unwrap() = true;
    }
}

pub fn run(case: &str, dir: &Path) -> Option<String> {
    let mut lib = Library::new();
    let l = &mut lib;
    let out = match case {
        "preupdate_blobwrite_and_depth" => {
            let db = open_mem(l);
            exec_ok(
                l,
                db,
                "CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);
                 CREATE TABLE t1(id INTEGER PRIMARY KEY, x INT);
                 CREATE TABLE t2(id INTEGER PRIMARY KEY, x INT);
                 CREATE TRIGGER tr1 AFTER INSERT ON t1 BEGIN INSERT INTO t2 VALUES(new.id, new.x+1); END;
                 CREATE TRIGGER tr2 AFTER INSERT ON t2 BEGIN UPDATE t SET b = x'11223344' WHERE id = 1; END;
                 INSERT INTO t VALUES(1, zeroblob(4));",
            );
            let log = Arc::new(Mutex::new(Vec::<String>::new()));
            let log_cb = log.clone();
            l.sqlite3_preupdate_hook(db, Some(Box::new(move |l, db_opt, op, z_db, z_tbl, i_key1, i_key2| {
                let d = db_opt.unwrap();
                let cnt = l.sqlite3_preupdate_count(d);
                let dep = l.sqlite3_preupdate_depth(d);
                let bw = l.sqlite3_preupdate_blobwrite(d);
                let mut old_s = Vec::new();
                let mut new_s = Vec::new();
                if op == SQLITE_UPDATE || op == SQLITE_DELETE {
                    for i in 0..cnt {
                        old_s.push(match l.sqlite3_preupdate_old(d, i) {
                            Ok(v) => fmt_val(l, v),
                            Err(e) => format!("e{}", e.code),
                        });
                    }
                }
                if op == SQLITE_UPDATE || op == SQLITE_INSERT {
                    for i in 0..cnt {
                        new_s.push(match l.sqlite3_preupdate_new(d, i) {
                            Ok(v) => fmt_val(l, v),
                            Err(e) => format!("e{}", e.code),
                        });
                    }
                }
                log_cb.lock().unwrap().push(format!(
                    "op={op} {}.{} k=({i_key1},{i_key2}) cnt={cnt} dep={dep} bw={bw} old=[{}] new=[{}]",
                    z_db.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                    z_tbl.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                    old_s.join(","),
                    new_s.join(",")
                ));
            })));

            exec_ok(l, db, "INSERT INTO t1 VALUES(10, 5);");
            exec_ok(l, db, "DELETE FROM t1 WHERE id=10;");
            let blob = l.sqlite3_blob_open(db, "main", "t", "b", 1, 1).unwrap();
            l.sqlite3_blob_write(blob, &[0xaa, 0xbb], 1).unwrap();
            l.sqlite3_blob_close(blob).unwrap();

            l.sqlite3_preupdate_hook(db, None);
            l.sqlite3_close(db).unwrap();
            let joined = log.lock().unwrap().join(" | ");
            joined
        }
        "wal_hook_autocheckpoint_and_modes" => {
            let path = CString::new(dir.join("wal.db").to_string_lossy().as_ref()).unwrap();
            let db = l.sqlite3_open(&path).unwrap();
            exec_ok(l, db, "PRAGMA journal_mode=WAL; CREATE TABLE t(id INTEGER PRIMARY KEY, v BLOB);");

            let calls = Arc::new(Mutex::new(Vec::<String>::new()));
            let calls_cb = calls.clone();
            l.sqlite3_wal_hook(db, Some(Box::new(move |_l, _db, z_db, n_pages| {
                calls_cb.lock().unwrap().push(format!(
                    "{}:{n_pages}",
                    z_db.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
                ));
                SQLITE_OK
            })));
            exec_ok(l, db, "INSERT INTO t VALUES(1, zeroblob(2000));");
            exec_ok(l, db, "INSERT INTO t VALUES(2, zeroblob(2000));");

            let (rc_noop, l0, c0) = match l.sqlite3_wal_checkpoint_v2(db, Some("main"), CheckpointMode(SQLITE_CHECKPOINT_NOOP)) {
                Ok((a, b)) => (0, a, b),
                Err(e) => (e.code, -99, -99),
            };
            let rc_pas = l.sqlite3_wal_checkpoint(db, Some("main")).map(|_| 0).unwrap_or_else(|e| e.code);
            let (rc_full, l1, c1) = match l.sqlite3_wal_checkpoint_v2(db, Some("main"), CheckpointMode(SQLITE_CHECKPOINT_FULL)) {
                Ok((a, b)) => (0, a, b),
                Err(e) => (e.code, -99, -99),
            };
            let (rc_rst, l2, c2) = match l.sqlite3_wal_checkpoint_v2(db, Some("main"), CheckpointMode(SQLITE_CHECKPOINT_RESTART)) {
                Ok((a, b)) => (0, a, b),
                Err(e) => (e.code, -99, -99),
            };
            exec_ok(l, db, "INSERT INTO t VALUES(3, zeroblob(2000));");
            let (rc_tr, l3, c3) = match l.sqlite3_wal_checkpoint_v2(db, Some("main"), CheckpointMode(SQLITE_CHECKPOINT_TRUNCATE)) {
                Ok((a, b)) => (0, a, b),
                Err(e) => (e.code, -99, -99),
            };

            let rc_auto = l.sqlite3_wal_autocheckpoint(db, 2).map(|_| 0).unwrap_or_else(|e| e.code);
            exec_ok(l, db, "INSERT INTO t VALUES(4, zeroblob(2000)); INSERT INTO t VALUES(5, zeroblob(2000));");
            let (rc_noop2, l4, c4) = match l.sqlite3_wal_checkpoint_v2(db, Some("main"), CheckpointMode(SQLITE_CHECKPOINT_NOOP)) {
                Ok((a, b)) => (0, a, b),
                Err(e) => (e.code, -99, -99),
            };

            let hooks_ok = calls.lock().unwrap().len() >= 2;
            l.sqlite3_close(db).unwrap();
            format!(
                "hooks={hooks_ok} noop={rc_noop}({},{}) pas={rc_pas} full={rc_full}({},{}) rst={rc_rst}({},{}) tr={rc_tr}({l3},{c3}) auto={rc_auto} after={rc_noop2}({},{})",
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
            let db = l.sqlite3_open(&path).unwrap();
            exec_ok(l, db, "CREATE TABLE t(x); INSERT INTO t VALUES(1);");
            let (rc_nonwal, l0, c0) = match l.sqlite3_wal_checkpoint_v2(db, Some("main"), CheckpointMode(SQLITE_CHECKPOINT_PASSIVE)) {
                Ok((a, b)) => (0, a, b),
                Err(e) => (e.code, 99, 99),
            };
            let rc_baddb = l.sqlite3_wal_checkpoint_v2(db, Some("nope"), CheckpointMode(SQLITE_CHECKPOINT_PASSIVE)).map(|_| 0).unwrap_or_else(|e| e.code);
            let rc_pas_bad = l.sqlite3_wal_checkpoint(db, Some("nope")).map(|_| 0).unwrap_or_else(|e| e.code);
            let rc_flush = l.sqlite3_db_cacheflush(db).map(|_| 0).unwrap_or_else(|e| e.code);
            l.sqlite3_close(db).unwrap();
            format!("nonwal={rc_nonwal}({l0},{c0}) baddb={rc_baddb} pas_bad={rc_pas_bad} flush={rc_flush}")
        }
        "overload_function_placeholder" => {
            let db = open_mem(l);
            let rc1 = l.sqlite3_overload_function(db, "my_vtab_fn", 1).map(|_| 0).unwrap_or_else(|e| e.code);
            let rc2 = l.sqlite3_overload_function(db, "my_vtab_fn", 1).map(|_| 0).unwrap_or_else(|e| e.code);
            let q1 = fmt_rows(query_strs(l, db, "SELECT my_vtab_fn(1)"));
            let rc_bad_arg = l.sqlite3_overload_function(db, "my_vtab_fn", -2).map(|_| 0).unwrap_or_else(|e| e.code);
            l.sqlite3_close(db).unwrap();
            format!("rc1={rc1} rc2={rc2} q1={q1} bad={rc_bad_arg}")
        }
        "last_insert_rowid_and_changes64" => {
            let db = open_mem(l);
            exec_ok(
                l,
                db,
                "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT);
                 CREATE TABLE log(x INT);
                 CREATE TRIGGER tr AFTER INSERT ON t BEGIN INSERT INTO log VALUES(new.id),(new.id+1); END;",
            );
            l.sqlite3_set_last_insert_rowid(db, 123_456_789_0123);
            let r0 = l.sqlite3_last_insert_rowid(db);
            exec_ok(l, db, "INSERT INTO t VALUES(10, 1),(20, 2),(30, 3);");
            let r1 = l.sqlite3_last_insert_rowid(db);
            let ch1 = l.sqlite3_changes64(db);
            let tot1 = l.sqlite3_total_changes64(db);
            exec_ok(l, db, "SELECT * FROM t;");
            let ch2 = l.sqlite3_changes64(db);
            let tot2 = l.sqlite3_total_changes64(db);
            l.sqlite3_close(db).unwrap();
            format!("r={r0},{r1} ch={ch1},{ch2} tot={tot1},{tot2}")
        }
        "errstr_extended_codes_and_error_offset" => {
            let db = open_mem(l);
            exec_ok(l, db, "CREATE TABLE t(id INTEGER PRIMARY KEY); INSERT INTO t VALUES(1);");
            let s_ok = l.sqlite3_errstr(ResultCode(SQLITE_OK)).map(|s| s.to_string_lossy().into_owned());
            let s_const = l.sqlite3_errstr(ResultCode(SQLITE_CONSTRAINT_PRIMARYKEY)).map(|s| s.to_string_lossy().into_owned());
            let s_unk = l.sqlite3_errstr(ResultCode(999999)).map(|s| s.to_string_lossy().into_owned());

            l.sqlite3_extended_result_codes(db, 0).unwrap();
            let e0 = exec_res(l, db, "INSERT INTO t VALUES(1);").unwrap_err();
            l.sqlite3_extended_result_codes(db, 1).unwrap();
            let e1 = exec_res(l, db, "INSERT INTO t VALUES(1);").unwrap_err();

            let mut offs = Vec::new();
            for sql in [
                "SELECT * FROM",
                "SELECT 'αβγ', FROM t",
                "SELECT 1;\n  SELECT * FROM nonexistent_table",
                "SELECT 1 + * 2",
            ] {
                let rc = match l.sqlite3_prepare_v2(db, Some(sql.as_bytes())) {
                    Ok((Some(st), _)) => { l.sqlite3_finalize(st).unwrap(); 0 }
                    Ok((None, _)) => 0,
                    Err(e) => e.code,
                };
                let off = l.sqlite3_error_offset(db);
                offs.push(format!("{rc}:{off}"));
            }
            let syserr = l.sqlite3_system_errno(db);
            l.sqlite3_close(db).unwrap();
            format!("str=({s_ok:?},{s_const:?},{s_unk:?}) e0={e0} e1={e1} offs={offs:?} syserr={syserr}")
        }
        "stmt_isexplain_explain_busy_readonly" => {
            let db = open_mem(l);
            exec_ok(l, db, "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT); INSERT INTO t VALUES(1,10),(2,20);");
            let mut results = Vec::new();
            for sql in [
                "SELECT id FROM t ORDER BY id",
                "EXPLAIN SELECT id FROM t",
                "EXPLAIN QUERY PLAN SELECT id FROM t",
                "INSERT INTO t VALUES(3,30)",
                "PRAGMA user_version",
            ] {
                let st = l.sqlite3_prepare_v2(db, Some(sql.as_bytes())).unwrap().0.unwrap();
                let is_exp = l.sqlite3_stmt_isexplain(st);
                let ro = l.sqlite3_stmt_readonly(st);
                let b0 = l.sqlite3_stmt_busy(st);
                let s1 = match l.sqlite3_step(st) {
                    Ok(Step::Row) => SQLITE_ROW,
                    Ok(Step::Done) => SQLITE_DONE,
                    Err(e) => e.code,
                };
                let b1 = l.sqlite3_stmt_busy(st);
                let _ = l.sqlite3_reset(st);
                let b2 = l.sqlite3_stmt_busy(st);
                let rc_exp = if is_exp == 0 && ro == 1 {
                    let rc_e = l.sqlite3_stmt_explain(st, 2).map(|_| 0).unwrap_or_else(|e| e.code);
                    let after = l.sqlite3_stmt_isexplain(st);
                    format!("exp=({rc_e},{after})")
                } else {
                    "na".to_string()
                };
                l.sqlite3_finalize(st).unwrap();
                results.push(format!("is={is_exp}:ro={ro}:busy={b0},{b1},{b2}:s1={s1}:{rc_exp}"));
            }
            l.sqlite3_close(db).unwrap();
            results.join(" | ")
        }
        "column_metadata_names_and_value" => {
            let db = open_mem(l);
            exec_ok(l, db, "ATTACH ':memory:' AS aux; CREATE TABLE main.t(a INT, b TEXT); CREATE TABLE aux.u(c REAL);
                INSERT INTO main.t VALUES(42, 'hi'); INSERT INTO aux.u VALUES(3.5);");
            let st = l.sqlite3_prepare_v2(db, Some(b"SELECT t.a AS alias_a, u.c, t.a + 1 FROM main.t, aux.u")).unwrap().0.unwrap();
            let mut meta = Vec::new();
            for i in 0..3 {
                let dn = l.sqlite3_column_database_name(st, i).map(|s| s.to_string_lossy().into_owned());
                let tn = l.sqlite3_column_table_name(st, i).map(|s| s.to_string_lossy().into_owned());
                let on = l.sqlite3_column_origin_name(st, i).map(|s| s.to_string_lossy().into_owned());
                meta.push(format!("{dn:?}/{tn:?}/{on:?}"));
            }
            assert_eq!(l.sqlite3_step(st), Ok(Step::Row));
            let mut vals = Vec::new();
            for i in 0..3 {
                let v = l.sqlite3_column_value(st, i);
                vals.push(fmt_val(l, v));
            }
            l.sqlite3_finalize(st).unwrap();
            l.sqlite3_close(db).unwrap();
            format!("meta={meta:?} vals={vals:?}")
        }
        "serialize_deserialize_readonly_and_resizeable" => {
            let db1 = open_mem(l);
            exec_ok(l, db1, "CREATE TABLE t(id INTEGER PRIMARY KEY, s TEXT); INSERT INTO t VALUES(1,'one');");
            let (p1, sz1) = l.sqlite3_serialize(db1, Some("main"), SerializeFlags(0));
            let p1 = p1.unwrap();
            let bytes1 = l.alloc_bytes(p1, sz1 as usize).to_vec();
            l.sqlite3_free(p1);

            let (p_nc, sz_nc) = l.sqlite3_serialize(db1, Some("main"), SerializeFlags::SQLITE_SERIALIZE_NOCOPY);
            let nc_eq = match p_nc {
                Some(p) => l.alloc_bytes(p, sz_nc as usize) == bytes1.as_slice(),
                None => false,
            };
            l.sqlite3_close(db1).unwrap();

            let db_ro = open_mem(l);
            let mut buf_ro = bytes1.clone();
            let rc_des_ro = l.sqlite3_deserialize(
                db_ro,
                Some("main"),
                Some(&mut buf_ro),
                bytes1.len() as i64,
                DeserializeFlags::SQLITE_DESERIALIZE_FREEONCLOSE | DeserializeFlags::SQLITE_DESERIALIZE_READONLY,
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            let q_ro = fmt_rows(query_strs(l, db_ro, "SELECT id, s FROM t"));
            let w_ro = exec_res(l, db_ro, "INSERT INTO t VALUES(2,'two')").unwrap_err();
            l.sqlite3_close(db_ro).unwrap();

            let db_rw = open_mem(l);
            let mut buf_rw = bytes1.clone();
            let rc_des_rw = l.sqlite3_deserialize(
                db_rw,
                Some("main"),
                Some(&mut buf_rw),
                bytes1.len() as i64,
                DeserializeFlags::SQLITE_DESERIALIZE_FREEONCLOSE | DeserializeFlags::SQLITE_DESERIALIZE_RESIZEABLE,
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            exec_ok(l, db_rw, "WITH RECURSIVE c(i) AS (SELECT 2 UNION ALL SELECT i+1 FROM c WHERE i<200)
                INSERT INTO t SELECT i, printf('x_%04d_%0200d', i, i) FROM c;");
            let (p2, sz2) = l.sqlite3_serialize(db_rw, Some("main"), SerializeFlags(0));
            let p2 = p2.unwrap();
            let bytes2 = l.alloc_bytes(p2, sz2 as usize).to_vec();
            l.sqlite3_free(p2);
            let cnt = fmt_rows(query_strs(l, db_rw, "SELECT count(*) FROM t"));
            l.sqlite3_close(db_rw).unwrap();
            format!("nc_eq={nc_eq} ro=({rc_des_ro},{q_ro},{w_ro}) rw=({rc_des_rw},{cnt},grew={})", bytes2.len() > sz1 as usize)
        }
        "carray_bind_and_v2_types" => {
            let db = open_mem(l);
            let st1 = l.sqlite3_prepare_v2(db, Some(b"SELECT value FROM carray(?1) ORDER BY value")).unwrap().0.unwrap();
            let mut ints32: Vec<u8> = [30i32, 10, 20].iter().flat_map(|v| v.to_ne_bytes()).collect();
            let rc1 = l.sqlite3_carray_bind(st1, 1, &mut ints32, 3, CarrayType(SQLITE_CARRAY_INT32)).map(|_| 0).unwrap_or_else(|e| e.code);
            let mut r1 = Vec::new();
            while l.sqlite3_step(st1) == Ok(Step::Row) {
                r1.push(l.sqlite3_column_int64(st1, 0));
            }
            l.sqlite3_finalize(st1).unwrap();

            let dropped = Arc::new(Mutex::new(false));
            let st2 = l.sqlite3_prepare_v2(db, Some(b"SELECT value FROM carray(?1)")).unwrap().0.unwrap();
            let mut ints64: Vec<u8> = [100i64, 200, -5].iter().flat_map(|v| v.to_ne_bytes()).collect();
            let rc2 = l.sqlite3_carray_bind_v2(
                st2,
                1,
                &mut ints64,
                3,
                CarrayType(SQLITE_CARRAY_INT64),
                Some(Box::new(DropFlag(dropped.clone()))),
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            let mut r2 = Vec::new();
            while l.sqlite3_step(st2) == Ok(Step::Row) {
                r2.push(l.sqlite3_column_int64(st2, 0));
            }
            l.sqlite3_finalize(st2).unwrap();

            let st3 = l.sqlite3_prepare_v2(db, Some(b"SELECT value FROM carray(?1)")).unwrap().0.unwrap();
            let mut dbls: Vec<u8> = [1.5f64, 2.25].iter().flat_map(|v| v.to_ne_bytes()).collect();
            let rc3 = l.sqlite3_carray_bind_v2(st3, 1, &mut dbls, 2, CarrayType(SQLITE_CARRAY_DOUBLE), None).map(|_| 0).unwrap_or_else(|e| e.code);
            let mut r3 = Vec::new();
            while l.sqlite3_step(st3) == Ok(Step::Row) {
                r3.push(format!("{:.2}", l.sqlite3_column_double(st3, 0)));
            }
            l.sqlite3_finalize(st3).unwrap();
            let was_dropped = *dropped.lock().unwrap();
            l.sqlite3_close(db).unwrap();
            format!("rc={rc1},{rc2},{rc3} dropped={was_dropped} r1={r1:?} r2={r2:?} r3={r3:?}")
        }
        "backup_remaining_pagecount_steps" => {
            let src = open_mem(l);
            let dst = open_mem(l);
            exec_ok(l, src, "CREATE TABLE t(id INTEGER PRIMARY KEY, x BLOB);
                WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<30)
                INSERT INTO t SELECT i, zeroblob(3000) FROM c;");
            let bk = l.sqlite3_backup_init(dst, "main", src, "main").unwrap();
            let mut steps = Vec::new();
            loop {
                let rc = match l.sqlite3_backup_step(bk, 2) {
                    Ok(BackupStep::More) => SQLITE_OK,
                    Ok(BackupStep::Done) => SQLITE_DONE,
                    Err(e) => e.code,
                };
                let rem = l.sqlite3_backup_remaining(bk);
                let pc = l.sqlite3_backup_pagecount(bk);
                steps.push(format!("{rc}:{rem}/{pc}"));
                if rc != SQLITE_OK {
                    break;
                }
            }
            let fin = l.sqlite3_backup_finish(bk).map(|_| 0).unwrap_or_else(|e| e.code);
            let cnt = fmt_rows(query_strs(l, dst, "SELECT count(*) FROM t"));
            l.sqlite3_close(src).unwrap();
            l.sqlite3_close(dst).unwrap();
            format!("fin={fin} cnt={cnt} steps=[{}]", steps.join(","))
        }
        "snapshot_get_cmp_open_recover_free" => {
            let path = CString::new(dir.join("snap.db").to_string_lossy().as_ref()).unwrap();
            let db1 = l.sqlite3_open(&path).unwrap();
            exec_ok(l, db1, "PRAGMA journal_mode=WAL; CREATE TABLE t(v INT); INSERT INTO t VALUES(1);");

            let db2 = l.sqlite3_open(&path).unwrap();
            exec_ok(l, db2, "PRAGMA application_id;");
            exec_ok(l, db2, "BEGIN;");
            let (rc_g1, s1) = match l.sqlite3_snapshot_get(db2, "main") {
                Ok(s) => (0, Some(s)),
                Err(e) => (e.code, None),
            };
            exec_ok(l, db2, "COMMIT;");

            exec_ok(l, db1, "INSERT INTO t VALUES(2);");
            exec_ok(l, db2, "BEGIN;");
            let (rc_g2, s2) = match l.sqlite3_snapshot_get(db2, "main") {
                Ok(s) => (0, Some(s)),
                Err(e) => (e.code, None),
            };
            exec_ok(l, db2, "COMMIT;");

            let (s1, s2) = (s1.unwrap(), s2.unwrap());
            let cmp_12 = l.sqlite3_snapshot_cmp(s1, s2).signum();
            let cmp_11 = l.sqlite3_snapshot_cmp(s1, s1);
            let cmp_21 = l.sqlite3_snapshot_cmp(s2, s1).signum();

            exec_ok(l, db2, "BEGIN;");
            let rc_open1 = l.sqlite3_snapshot_open(db2, "main", s1).map(|_| 0).unwrap_or_else(|e| e.code);
            let q_s1 = fmt_rows(query_strs(l, db2, "SELECT v FROM t ORDER BY v"));
            exec_ok(l, db2, "COMMIT;");

            exec_ok(l, db2, "BEGIN;");
            let rc_open2 = l.sqlite3_snapshot_open(db2, "main", s2).map(|_| 0).unwrap_or_else(|e| e.code);
            let q_s2 = fmt_rows(query_strs(l, db2, "SELECT v FROM t ORDER BY v"));
            exec_ok(l, db2, "COMMIT;");

            l.sqlite3_snapshot_free(s1);
            l.sqlite3_snapshot_free(s2);
            l.sqlite3_close(db2).unwrap();
            l.sqlite3_close(db1).unwrap();

            let db3 = l.sqlite3_open(&path).unwrap();
            let rc_rec = l.sqlite3_snapshot_recover(db3, "main").map(|_| 0).unwrap_or_else(|e| e.code);
            l.sqlite3_close(db3).unwrap();
            format!("get={rc_g1},{rc_g2} cmp={cmp_12},{cmp_11},{cmp_21} open={rc_open1}({q_s1}),{rc_open2}({q_s2}) rec={rc_rec}")
        }
        "prepare_legacy_vs_v3_and_expired" => {
            let db = open_mem(l);
            exec_ok(l, db, "CREATE TABLE t(id INTEGER PRIMARY KEY); INSERT INTO t VALUES(1);");
            let (st_leg, tail) = match l.sqlite3_prepare(db, Some(b"INSERT INTO t VALUES(1); SELECT 2")) {
                Ok((Some(s), t)) => (s, t),
                _ => panic!("prepare failed"),
            };
            let rc_p1 = 0;
            let exp0 = l.sqlite3_expired(st_leg);
            let step_leg = match l.sqlite3_step(st_leg) {
                Ok(Step::Row) => SQLITE_ROW,
                Ok(Step::Done) => SQLITE_DONE,
                Err(e) => e.code,
            };
            let rst_leg = l.sqlite3_reset(st_leg).map(|_| 0).unwrap_or_else(|e| e.code);
            let tail_s = Some(String::from_utf8_lossy(tail).into_owned());
            l.sqlite3_finalize(st_leg).unwrap();

            let (st_v3, tail3) = l.sqlite3_prepare_v3(
                db,
                Some(b"SELECT id FROM t; SELECT 9"),
                PrepareFlags::SQLITE_PREPARE_PERSISTENT | PrepareFlags::SQLITE_PREPARE_NORMALIZE,
            ).unwrap();
            let st_v3 = st_v3.unwrap();
            let rc_p3 = 0;
            let exp1 = l.sqlite3_expired(st_v3);
            let tail3_s = Some(String::from_utf8_lossy(tail3).into_owned());
            l.sqlite3_finalize(st_v3).unwrap();

            let rc_nv = match l.sqlite3_prepare_v3(db, Some(b"SELECT * FROM sqlite_dbpage"), PrepareFlags::SQLITE_PREPARE_NO_VTAB) {
                Ok((Some(s), _)) => { l.sqlite3_finalize(s).unwrap(); 0 }
                Ok((None, _)) => 0,
                Err(e) => e.code,
            };
            l.sqlite3_close(db).unwrap();
            format!("leg=({rc_p1},{exp0},{step_leg},{rst_leg},{tail_s:?}) v3=({rc_p3},{exp1},{tail3_s:?}) nv={rc_nv}")
        }
        "context_db_handle_and_aggregate_count" => {
            let db = open_mem(l);
            exec_ok(l, db, "CREATE TABLE t(x INT); INSERT INTO t VALUES(1),(2),(3);");
            l.sqlite3_create_function(
                db,
                "ctx_chg",
                0,
                FunctionFlags(SQLITE_UTF8),
                Some(Box::new(|l, ctx_opt, _| {
                    let ctx = ctx_opt.unwrap();
                    let d = l.sqlite3_context_db_handle(ctx).unwrap();
                    let ch = l.sqlite3_changes64(d);
                    l.sqlite3_result_int64(ctx, ch);
                })),
                None,
                None,
            ).unwrap();
            let agg_last = Arc::new(Mutex::new(0i64));
            let al1 = agg_last.clone();
            let al2 = agg_last.clone();
            l.sqlite3_create_function(
                db,
                "my_cnt",
                1,
                FunctionFlags(SQLITE_UTF8),
                None,
                Some(Box::new(move |l, ctx_opt, _| {
                    let ctx = ctx_opt.unwrap();
                    let cnt = l.sqlite3_aggregate_count(ctx);
                    *al1.lock().unwrap() = cnt as i64;
                })),
                Some(Box::new(move |l, ctx_opt| {
                    let ctx = ctx_opt.unwrap();
                    let cnt = l.sqlite3_aggregate_count(ctx);
                    let last = *al2.lock().unwrap();
                    l.sqlite3_result_int64(ctx, (cnt as i64) * 100 + last);
                })),
            ).unwrap();
            let st = l.sqlite3_prepare_v2(db, Some(b"SELECT ctx_chg(), my_cnt(x) FROM t")).unwrap().0.unwrap();
            let same_db = l.sqlite3_db_handle(st) == Some(db);
            assert_eq!(l.sqlite3_step(st), Ok(Step::Row));
            let c0 = l.sqlite3_column_int64(st, 0);
            let c1 = l.sqlite3_column_int64(st, 1);
            l.sqlite3_finalize(st).unwrap();
            l.sqlite3_close(db).unwrap();
            format!("same_db={same_db} c0={c0} c1={c1}")
        }
        "result_str_copy_xfer_finish" => {
            let db = open_mem(l);
            l.sqlite3_create_function(
                db,
                "rstr",
                1,
                FunctionFlags(SQLITE_UTF8),
                Some(Box::new(|l, ctx_opt, args| {
                    let ctx = ctx_opt.unwrap();
                    let mode = l.sqlite3_value_int(args[0]);
                    let d = l.sqlite3_context_db_handle(ctx);
                    let s = l.sqlite3_str_new(d).unwrap();
                    l.sqlite3_str_appendall(s, "abc_");
                    l.sqlite3_str_appendall(s, "xyz");
                    l.sqlite3_result_str(ctx, s, StrResult(mode));
                    if mode != SQLITE_FINISH {
                        let _ = l.sqlite3_str_finish(s);
                    }
                })),
                None,
                None,
            ).unwrap();
            let rows = fmt_rows(query_strs(l, db, &format!("SELECT rstr({SQLITE_COPY}), rstr({SQLITE_XFER}), rstr({SQLITE_FINISH})")));
            l.sqlite3_close(db).unwrap();
            rows
        }
        "soft_heap_limit_and_status" => {
            l.sqlite3_soft_heap_limit(1_000_000);
            let q1 = l.sqlite3_soft_heap_limit64(-1);
            l.sqlite3_soft_heap_limit(0);
            let q2 = l.sqlite3_soft_heap_limit64(-1);
            let (cur, hw) = l.sqlite3_status(Status(SQLITE_STATUS_MEMORY_USED), 0).unwrap();
            let p = l.sqlite3_malloc64(100_000).unwrap();
            let (cur2, hw2) = l.sqlite3_status(Status(SQLITE_STATUS_MEMORY_USED), 1).unwrap();
            l.sqlite3_free(p);
            format!("soft=({q1},{q2}) st=(0,0) hw_ok={} inc_ok={}", hw >= cur, hw2 >= hw && cur2 > cur)
        }
        "compileoption_and_threadsafe" => {
            let ts = l.sqlite3_threadsafe();
            let mut opts = Vec::new();
            let mut i = 0;
            loop {
                match l.sqlite3_compileoption_get(i) {
                    None => break,
                    Some(c) => {
                        let s = c.to_string_lossy().into_owned();
                        if !s.starts_with("COMPILER=") {
                            opts.push(s);
                        }
                    }
                }
                i += 1;
            }
            opts.sort();
            format!(
                "ts={ts} has_session={} has_preupdate={} opts={opts:?}",
                opts.iter().any(|s| s == "ENABLE_SESSION"),
                opts.iter().any(|s| s == "ENABLE_PREUPDATE_HOOK")
            )
        }
        "setlk_timeout_and_control" => {
            let db = open_mem(l);
            let rc1 = l.sqlite3_setlk_timeout(db, 100, SetlkFlags::SQLITE_SETLK_BLOCK_ON_CONNECT).map(|_| 0).unwrap_or_else(|e| e.code);
            let rc2 = l.sqlite3_setlk_timeout(db, 0, SetlkFlags(0)).map(|_| 0).unwrap_or_else(|e| e.code);
            let rc3 = l.sqlite3_setlk_timeout(db, 50, SetlkFlags(9999)).map(|_| 0).unwrap_or_else(|e| e.code);
            let ver = l.sqlite3_libversion().map(|s| s.to_string_lossy().into_owned());
            l.sqlite3_close(db).unwrap();
            format!("rc={rc1},{rc2},{rc3} ver={ver:?}")
        }
        _ => return None,
    };
    Some(out)
}
