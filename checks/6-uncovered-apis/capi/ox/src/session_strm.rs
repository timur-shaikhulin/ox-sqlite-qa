use crate::util::*;
use ox_sqlite::*;
use std::path::Path;
use std::sync::{Arc, Mutex};

pub const CASES: &[&str] = &[
    "strm_session_changeset_and_patchset",
    "strm_session_output_error",
    "strm_changeset_invert_1byte_3byte_7byte",
    "strm_changeset_invert_empty_and_errors",
    "strm_changeset_concat_chunks_and_errors",
    "strm_changeset_start_1byte_chunks",
    "strm_changeset_start_v2_invert_chunks",
    "strm_changeset_start_midstream_error",
    "strm_changeset_apply_1byte_chunks",
    "strm_changeset_apply_v2_and_v3_chunks",
    "strm_changeset_apply_input_errors",
    "strm_changegroup_add_and_output_chunks",
    "strm_changegroup_empty_and_errors",
    "strm_large_changeset_roundtrip",
];

fn make_in(data: Vec<u8>, chunk: usize, fail_after: Option<(usize, i32)>) -> Box<dyn Fn(&mut Library, &mut [u8], &mut i32) -> i32 + Send + Sync> {
    let pos = Arc::new(Mutex::new(0usize));
    Box::new(move |_l: &mut Library, buf: &mut [u8], pn: &mut i32| -> i32 {
        let mut p = pos.lock().unwrap();
        if let Some((limit, code)) = fail_after {
            if *p >= limit {
                return code;
            }
        }
        let cap = (*pn).max(0) as usize;
        let rem = data.len().saturating_sub(*p);
        let n = rem.min(cap).min(chunk).min(buf.len());
        if n > 0 {
            buf[..n].copy_from_slice(&data[*p..*p + n]);
            *p += n;
        }
        *pn = n as i32;
        SQLITE_OK
    })
}

fn make_out(out: Arc<Mutex<Vec<u8>>>, calls_out: Arc<Mutex<usize>>, fail_on_call: Option<(usize, i32)>) -> Box<dyn Fn(&mut Library, &[u8]) -> i32 + Send + Sync> {
    Box::new(move |_l: &mut Library, data: &[u8]| -> i32 {
        let mut c = calls_out.lock().unwrap();
        *c += 1;
        if let Some((target, code)) = fail_on_call {
            if *c >= target {
                return code;
            }
        }
        out.lock().unwrap().extend_from_slice(data);
        SQLITE_OK
    })
}

fn omit_conflict() -> Option<Box<dyn Fn(&mut Library, i32, Option<Handle<sqlite3_changeset_iter>>) -> i32 + Send + Sync>> {
    Some(Box::new(|_, _, _| SQLITE_CHANGESET_OMIT))
}

fn replace_conflict() -> Option<Box<dyn Fn(&mut Library, i32, Option<Handle<sqlite3_changeset_iter>>) -> i32 + Send + Sync>> {
    Some(Box::new(|_, e, _| match e {
        SQLITE_CHANGESET_DATA | SQLITE_CHANGESET_CONFLICT => SQLITE_CHANGESET_REPLACE,
        _ => SQLITE_CHANGESET_OMIT,
    }))
}

fn make_sample_db_and_sess(l: &mut Library) -> (Handle<sqlite3>, Handle<sqlite3_session>) {
    let db = open_mem(l);
    exec_ok(l, db, "CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT, b BLOB, c REAL); INSERT INTO t VALUES(1,'init',x'0102',1.25),(2,'del',x'ff',2.5);");
    let sess = l.sqlite3session_create(db, "main").unwrap();
    l.sqlite3session_attach(sess, None).unwrap();
    exec_ok(l, db, "INSERT INTO t VALUES(3,'new',x'aabbcc',3.75); UPDATE t SET a='changed' WHERE id=1; DELETE FROM t WHERE id=2;");
    (db, sess)
}

fn dump_iter(l: &mut Library, it: Handle<sqlite3_changeset_iter>) -> String {
    let mut items = Vec::new();
    loop {
        match l.sqlite3changeset_next(it) {
            Ok(Step::Done) => break,
            Ok(Step::Row) => {}
            Err(e) => {
                items.push(format!("err={}", e.code));
                break;
            }
        }
        let (tab, nc, op, ind) = l.sqlite3changeset_op(it).unwrap();
        let tname = tab.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        items.push(format!("{tname}:{op}:{nc}:{ind}"));
    }
    items.sort();
    let fin = match l.sqlite3changeset_finalize(it) {
        Ok(()) => 0,
        Err(e) => e.code,
    };
    format!("fin={fin}:{}", items.join(","))
}

pub fn run(case: &str, _dir: &Path) -> Option<String> {
    let mut lib = Library::new();
    let l = &mut lib;
    let out = match case {
        "strm_session_changeset_and_patchset" => {
            let mut strmsz = 17i32.to_ne_bytes();
            let rc_cfg = l.sqlite3session_config(SessionConfig(SQLITE_SESSION_CONFIG_STRMSIZE), &mut strmsz).map(|_| 0).unwrap_or_else(|e| e.code);
            let strmsz_v = i32::from_ne_bytes(strmsz);
            let (db, sess) = make_sample_db_and_sess(l);

            let cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            let buf_cs = Arc::new(Mutex::new(Vec::new()));
            let calls_cs = Arc::new(Mutex::new(0usize));
            l.sqlite3session_changeset_strm(sess, Some(make_out(buf_cs.clone(), calls_cs.clone(), None))).unwrap();

            let ps = l.sqlite3session_patchset(sess).unwrap().unwrap_or_default();
            let buf_ps = Arc::new(Mutex::new(Vec::new()));
            let calls_ps = Arc::new(Mutex::new(0usize));
            l.sqlite3session_patchset_strm(sess, Some(make_out(buf_ps.clone(), calls_ps.clone(), None))).unwrap();

            let mut restore = 1024i32.to_ne_bytes();
            let _ = l.sqlite3session_config(SessionConfig(SQLITE_SESSION_CONFIG_STRMSIZE), &mut restore);

            l.sqlite3session_delete(sess);
            l.sqlite3_close(db).unwrap();
            format!(
                "cfg={rc_cfg}:{strmsz_v} cs_eq={} ps_eq={} cs_calls={} ps_calls={} hashes={:x},{:x}",
                cs == *buf_cs.lock().unwrap(),
                ps == *buf_ps.lock().unwrap(),
                *calls_cs.lock().unwrap() > 1,
                *calls_ps.lock().unwrap() > 1,
                fnv1a(&cs),
                fnv1a(&ps)
            )
        }
        "strm_session_output_error" => {
            let mut strmsz = 8i32.to_ne_bytes();
            let _ = l.sqlite3session_config(SessionConfig(SQLITE_SESSION_CONFIG_STRMSIZE), &mut strmsz);
            let (db, sess) = make_sample_db_and_sess(l);
            let rc1 = l.sqlite3session_changeset_strm(
                sess,
                Some(make_out(Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(0)), Some((1, SQLITE_IOERR_WRITE)))),
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            let rc2 = l.sqlite3session_patchset_strm(
                sess,
                Some(make_out(Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(0)), Some((2, SQLITE_ABORT)))),
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            let mut restore = 1024i32.to_ne_bytes();
            let _ = l.sqlite3session_config(SessionConfig(SQLITE_SESSION_CONFIG_STRMSIZE), &mut restore);
            l.sqlite3session_delete(sess);
            l.sqlite3_close(db).unwrap();
            format!("rc1={rc1} rc2={rc2}")
        }
        "strm_changeset_invert_1byte_3byte_7byte" => {
            let (db, sess) = make_sample_db_and_sess(l);
            let cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);
            l.sqlite3_close(db).unwrap();

            let inv = l.sqlite3changeset_invert(&cs).unwrap().unwrap_or_default();
            let mut eqs = Vec::new();
            for chunk in [1usize, 3, 7] {
                let sout = Arc::new(Mutex::new(Vec::new()));
                l.sqlite3changeset_invert_strm(
                    Some(make_in(cs.clone(), chunk, None)),
                    Some(make_out(sout.clone(), Arc::new(Mutex::new(0)), None)),
                ).unwrap();
                eqs.push(format!("{chunk}:{}", inv == *sout.lock().unwrap()));
            }
            format!("{} hash={:x}", eqs.join(","), fnv1a(&inv))
        }
        "strm_changeset_invert_empty_and_errors" => {
            let (db, sess) = make_sample_db_and_sess(l);
            let cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);
            l.sqlite3_close(db).unwrap();

            let sout0 = Arc::new(Mutex::new(Vec::new()));
            let rc0 = l.sqlite3changeset_invert_strm(
                Some(make_in(Vec::new(), 1, None)),
                Some(make_out(sout0.clone(), Arc::new(Mutex::new(0)), None)),
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            let rc_in = l.sqlite3changeset_invert_strm(
                Some(make_in(cs.clone(), 2, Some((5, SQLITE_IOERR_READ)))),
                Some(make_out(Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(0)), None)),
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            let rc_out = l.sqlite3changeset_invert_strm(
                Some(make_in(cs, 4, None)),
                Some(make_out(Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(0)), Some((1, SQLITE_IOERR_WRITE)))),
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            format!("rc0={rc0}:{} rc_in={rc_in} rc_out={rc_out}", sout0.lock().unwrap().len())
        }
        "strm_changeset_concat_chunks_and_errors" => {
            let db = open_mem(l);
            exec_ok(l, db, "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);");
            let s1 = l.sqlite3session_create(db, "main").unwrap();
            l.sqlite3session_attach(s1, None).unwrap();
            exec_ok(l, db, "INSERT INTO t VALUES(1,'a'),(2,'b');");
            let mut cs1 = l.sqlite3session_changeset(s1).unwrap().unwrap_or_default();
            l.sqlite3session_delete(s1);

            let s2 = l.sqlite3session_create(db, "main").unwrap();
            l.sqlite3session_attach(s2, None).unwrap();
            exec_ok(l, db, "UPDATE t SET v='aa' WHERE id=1; DELETE FROM t WHERE id=2; INSERT INTO t VALUES(3,'c');");
            let mut cs2 = l.sqlite3session_changeset(s2).unwrap().unwrap_or_default();
            l.sqlite3session_delete(s2);
            l.sqlite3_close(db).unwrap();

            let non_strm = l.sqlite3changeset_concat(&mut cs1, &mut cs2).unwrap().unwrap_or_default();
            let sout = Arc::new(Mutex::new(Vec::new()));
            let rc_ok = l.sqlite3changeset_concat_strm(
                Some(make_in(cs1.clone(), 1, None)),
                Some(make_in(cs2.clone(), 3, None)),
                Some(make_out(sout.clone(), Arc::new(Mutex::new(0)), None)),
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            let rc_ea = l.sqlite3changeset_concat_strm(
                Some(make_in(cs1.clone(), 1, Some((3, SQLITE_IOERR_READ)))),
                Some(make_in(cs2.clone(), 3, None)),
                Some(make_out(Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(0)), None)),
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            let rc_eb = l.sqlite3changeset_concat_strm(
                Some(make_in(cs1, 5, None)),
                Some(make_in(cs2, 2, Some((3, SQLITE_ABORT)))),
                Some(make_out(Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(0)), None)),
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            format!("rc={rc_ok},{rc_ea},{rc_eb} eq={} hash={:x}", non_strm == *sout.lock().unwrap(), fnv1a(&non_strm))
        }
        "strm_changeset_start_1byte_chunks" => {
            let (db, sess) = make_sample_db_and_sess(l);
            let mut cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);
            l.sqlite3_close(db).unwrap();

            let it1 = l.sqlite3changeset_start(&mut cs).unwrap();
            let d1 = dump_iter(l, it1);
            let it2 = l.sqlite3changeset_start_strm(Some(make_in(cs, 1, None))).unwrap();
            let d2 = dump_iter(l, it2);
            format!("eq={} {d2}", d1 == d2)
        }
        "strm_changeset_start_v2_invert_chunks" => {
            let (db, sess) = make_sample_db_and_sess(l);
            let mut cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);
            l.sqlite3_close(db).unwrap();

            let it1 = l.sqlite3changeset_start_v2(&mut cs, ChangesetStartFlags(SQLITE_CHANGESETSTART_INVERT)).unwrap();
            let d1 = dump_iter(l, it1);
            let it2 = l.sqlite3changeset_start_v2_strm(
                Some(make_in(cs, 2, None)),
                ChangesetStartFlags(SQLITE_CHANGESETSTART_INVERT),
            ).unwrap();
            let d2 = dump_iter(l, it2);
            format!("eq={} {d2}", d1 == d2)
        }
        "strm_changeset_start_midstream_error" => {
            let (db, sess) = make_sample_db_and_sess(l);
            let cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);
            l.sqlite3_close(db).unwrap();

            match l.sqlite3changeset_start_strm(Some(make_in(cs, 2, Some((6, SQLITE_IOERR_READ))))) {
                Err(e) => format!("start_err={}", e.code),
                Ok(it) => {
                    let mut steps = 0;
                    let mut last_s = SQLITE_OK;
                    loop {
                        match l.sqlite3changeset_next(it) {
                            Ok(Step::Row) => steps += 1,
                            Ok(Step::Done) => { last_s = SQLITE_DONE; break; }
                            Err(e) => { last_s = e.code; break; }
                        }
                    }
                    let fin = l.sqlite3changeset_finalize(it).map(|_| 0).unwrap_or_else(|e| e.code);
                    format!("steps={steps}:last={last_s}:fin={fin}")
                }
            }
        }
        "strm_changeset_apply_1byte_chunks" => {
            let (db, sess) = make_sample_db_and_sess(l);
            let mut cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);
            l.sqlite3_close(db).unwrap();

            let init = "CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT, b BLOB, c REAL); INSERT INTO t VALUES(1,'init',x'0102',1.25),(2,'del',x'ff',2.5);";
            let db1 = open_mem(l); exec_ok(l, db1, init);
            let db2 = open_mem(l); exec_ok(l, db2, init);

            l.sqlite3changeset_apply(db1, &mut cs, None, omit_conflict()).unwrap();
            l.sqlite3changeset_apply_strm(db2, Some(make_in(cs, 1, None)), None, omit_conflict()).unwrap();

            let r1 = fmt_rows(query_strs(l, db1, "SELECT id, a, b, c FROM t ORDER BY id"));
            let r2 = fmt_rows(query_strs(l, db2, "SELECT id, a, b, c FROM t ORDER BY id"));
            l.sqlite3_close(db1).unwrap(); l.sqlite3_close(db2).unwrap();
            format!("eq={} rows={r2}", r1 == r2)
        }
        "strm_changeset_apply_v2_and_v3_chunks" => {
            let (db, sess) = make_sample_db_and_sess(l);
            let cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);
            l.sqlite3_close(db).unwrap();

            let init = "CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT, b BLOB, c REAL); INSERT INTO t VALUES(1,'other',x'0102',1.25),(2,'del',x'ff',2.5);";
            let db2 = open_mem(l); exec_ok(l, db2, init);
            let db3 = open_mem(l); exec_ok(l, db3, init);

            let b2 = l.sqlite3changeset_apply_v2_strm(
                db2,
                Some(make_in(cs.clone(), 3, None)),
                None,
                replace_conflict(),
                ChangesetApplyFlags(0),
            ).unwrap().unwrap_or_default();
            let b3 = l.sqlite3changeset_apply_v3_strm(
                db3,
                Some(make_in(cs, 5, None)),
                Some(Box::new(|_, _| 1)),
                replace_conflict(),
                ChangesetApplyFlags(0),
            ).unwrap().unwrap_or_default();

            let r2 = fmt_rows(query_strs(l, db2, "SELECT id, a, b, c FROM t ORDER BY id"));
            let r3 = fmt_rows(query_strs(l, db3, "SELECT id, a, b, c FROM t ORDER BY id"));
            l.sqlite3_close(db2).unwrap(); l.sqlite3_close(db3).unwrap();
            format!("reb_eq={} rows_eq={} len={} hash={:x} rows={r2}", b2 == b3, r2 == r3, b2.len(), fnv1a(&b2))
        }
        "strm_changeset_apply_input_errors" => {
            let (db, sess) = make_sample_db_and_sess(l);
            let cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);

            let r1 = l.sqlite3changeset_apply_strm(db, Some(make_in(cs.clone(), 2, Some((4, SQLITE_IOERR_READ)))), None, omit_conflict()).map(|_| 0).unwrap_or_else(|e| e.code);
            let r2 = l.sqlite3changeset_apply_v2_strm(db, Some(make_in(cs.clone(), 2, Some((4, SQLITE_ABORT)))), None, omit_conflict(), ChangesetApplyFlags(0)).map(|_| 0).unwrap_or_else(|e| e.code);
            let r3 = l.sqlite3changeset_apply_v3_strm(db, Some(make_in(cs, 2, Some((4, SQLITE_CORRUPT)))), Some(Box::new(|_, _| 1)), omit_conflict(), ChangesetApplyFlags(0)).map(|_| 0).unwrap_or_else(|e| e.code);
            l.sqlite3_close(db).unwrap();
            format!("{r1},{r2},{r3}")
        }
        "strm_changegroup_add_and_output_chunks" => {
            let db = open_mem(l);
            exec_ok(l, db, "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT);");
            let s1 = l.sqlite3session_create(db, "main").unwrap();
            l.sqlite3session_attach(s1, None).unwrap();
            exec_ok(l, db, "INSERT INTO t VALUES(1,10),(2,20);");
            let mut cs1 = l.sqlite3session_changeset(s1).unwrap().unwrap_or_default();
            l.sqlite3session_delete(s1);

            let s2 = l.sqlite3session_create(db, "main").unwrap();
            l.sqlite3session_attach(s2, None).unwrap();
            exec_ok(l, db, "UPDATE t SET v=15 WHERE id=1;");
            let mut cs2 = l.sqlite3session_changeset(s2).unwrap().unwrap_or_default();
            l.sqlite3session_delete(s2);
            l.sqlite3_close(db).unwrap();

            let cg1 = l.sqlite3changegroup_new().unwrap();
            l.sqlite3changegroup_add(cg1, &mut cs1).unwrap();
            l.sqlite3changegroup_add(cg1, &mut cs2).unwrap();
            let non_strm = l.sqlite3changegroup_output(cg1).unwrap().unwrap_or_default();
            l.sqlite3changegroup_delete(cg1);

            let cg2 = l.sqlite3changegroup_new().unwrap();
            l.sqlite3changegroup_add_strm(cg2, Some(make_in(cs1, 1, None))).unwrap();
            l.sqlite3changegroup_add_strm(cg2, Some(make_in(cs2, 7, None))).unwrap();
            let sout = Arc::new(Mutex::new(Vec::new()));
            l.sqlite3changegroup_output_strm(cg2, Some(make_out(sout.clone(), Arc::new(Mutex::new(0)), None))).unwrap();
            l.sqlite3changegroup_delete(cg2);

            format!("eq={} len={} hash={:x}", non_strm == *sout.lock().unwrap(), non_strm.len(), fnv1a(&non_strm))
        }
        "strm_changegroup_empty_and_errors" => {
            let (db, sess) = make_sample_db_and_sess(l);
            let cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);
            l.sqlite3_close(db).unwrap();

            let cg = l.sqlite3changegroup_new().unwrap();
            let rc_add0 = l.sqlite3changegroup_add_strm(cg, Some(make_in(Vec::new(), 1, None))).map(|_| 0).unwrap_or_else(|e| e.code);
            let sout0 = Arc::new(Mutex::new(Vec::new()));
            let rc_out0 = l.sqlite3changegroup_output_strm(cg, Some(make_out(sout0.clone(), Arc::new(Mutex::new(0)), None))).map(|_| 0).unwrap_or_else(|e| e.code);
            let rc_in_err = l.sqlite3changegroup_add_strm(cg, Some(make_in(cs.clone(), 2, Some((4, SQLITE_IOERR_READ))))).map(|_| 0).unwrap_or_else(|e| e.code);
            l.sqlite3changegroup_add_strm(cg, Some(make_in(cs, 16, None))).unwrap();
            let rc_out_err = l.sqlite3changegroup_output_strm(cg, Some(make_out(Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(0)), Some((1, SQLITE_IOERR_WRITE))))).map(|_| 0).unwrap_or_else(|e| e.code);
            l.sqlite3changegroup_delete(cg);
            format!("rc={rc_add0},{rc_out0}({}),{rc_in_err},{rc_out_err}", sout0.lock().unwrap().len())
        }
        "strm_large_changeset_roundtrip" => {
            let db1 = open_mem(l);
            let db2 = open_mem(l);
            let schema = "CREATE TABLE a(id INTEGER PRIMARY KEY, txt TEXT, raw BLOB);
                CREATE TABLE b(k1 TEXT, k2 INT, val REAL, PRIMARY KEY(k1, k2)) WITHOUT ROWID;";
            exec_ok(l, db1, schema);
            exec_ok(l, db2, schema);

            let sess = l.sqlite3session_create(db1, "main").unwrap();
            l.sqlite3session_attach(sess, None).unwrap();
            exec_ok(l, db1, "WITH RECURSIVE cnt(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM cnt WHERE i<200)
                INSERT INTO a SELECT i, printf('row_%04d_αβγ', i), zeroblob(150) FROM cnt;
                WITH RECURSIVE cnt(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM cnt WHERE i<100)
                INSERT INTO b SELECT printf('k%d', i%10), i, i*0.125 FROM cnt;");

            let buf_cs = Arc::new(Mutex::new(Vec::new()));
            l.sqlite3session_changeset_strm(sess, Some(make_out(buf_cs.clone(), Arc::new(Mutex::new(0)), None))).unwrap();
            l.sqlite3session_delete(sess);
            let cs_bytes = buf_cs.lock().unwrap().clone();

            let cg = l.sqlite3changegroup_new().unwrap();
            l.sqlite3changegroup_add_strm(cg, Some(make_in(cs_bytes.clone(), 64, None))).unwrap();
            let buf_cg = Arc::new(Mutex::new(Vec::new()));
            l.sqlite3changegroup_output_strm(cg, Some(make_out(buf_cg.clone(), Arc::new(Mutex::new(0)), None))).unwrap();
            l.sqlite3changegroup_delete(cg);
            let cg_bytes = buf_cg.lock().unwrap().clone();

            l.sqlite3changeset_apply_v2_strm(db2, Some(make_in(cg_bytes.clone(), 37, None)), None, omit_conflict(), ChangesetApplyFlags(0)).unwrap();

            let buf_inv = Arc::new(Mutex::new(Vec::new()));
            l.sqlite3changeset_invert_strm(Some(make_in(cg_bytes, 53, None)), Some(make_out(buf_inv.clone(), Arc::new(Mutex::new(0)), None))).unwrap();
            let inv_bytes = buf_inv.lock().unwrap().clone();

            let cnt_mid = fmt_rows(query_strs(l, db2, "SELECT (SELECT count(*) FROM a), (SELECT count(*) FROM b)"));
            l.sqlite3changeset_apply_strm(db2, Some(make_in(inv_bytes, 41, None)), None, omit_conflict()).unwrap();
            let cnt_end = fmt_rows(query_strs(l, db2, "SELECT (SELECT count(*) FROM a), (SELECT count(*) FROM b)"));

            l.sqlite3_close(db1).unwrap();
            l.sqlite3_close(db2).unwrap();
            format!("len={} hash={:x} mid={cnt_mid} end={cnt_end}", cs_bytes.len(), fnv1a(&cs_bytes))
        }
        _ => return None,
    };
    Some(out)
}
