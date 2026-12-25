use crate::util::*;
use ox_sqlite::*;
use std::ffi::CStr;
use std::path::Path;
use std::sync::{Arc, Mutex};

pub const CASES: &[&str] = &[
    "rebaser_concurrent_insert_omit_vs_replace",
    "rebaser_concurrent_update_data_conflict",
    "rebaser_concurrent_delete_vs_update",
    "rebaser_rebase_strm_tiny_chunks",
    "rebaser_rebase_strm_io_errors",
    "rebaser_multiple_rebases_same_instance",
    "rebaser_empty_rebase_and_noop",
    "session_table_filter_selective",
    "session_enable_disable_isempty_memory",
    "session_indirect_and_triggers",
    "session_object_config_size_and_rowid",
    "session_diff_tables_and_errors",
    "changeset_iter_op_pk_old_new_conflict",
    "changeset_fk_conflicts_and_flags",
    "changeset_apply_v3_per_change_filter",
    "changeset_start_v2_invert_flag",
    "changegroup_schema_and_add_change",
    "changegroup_manual_change_builders_and_config",
];

#[derive(Default)]
struct ConflictLog {
    log: Vec<String>,
}

fn make_conflict_cb(
    ins: i32,
    data: i32,
    nf: i32,
    capture_vals: bool,
    capture_fk: bool,
    log: Arc<Mutex<ConflictLog>>,
) -> Option<Box<dyn Fn(&mut Library, i32, Option<Handle<sqlite3_changeset_iter>>) -> i32 + Send + Sync>> {
    Some(Box::new(move |l: &mut Library, e_conflict: i32, it_opt: Option<Handle<sqlite3_changeset_iter>>| -> i32 {
        let it = it_opt.unwrap();
        let (tname, ncol, op) = match l.sqlite3changeset_op(it) {
            Ok((tab, ncol, op, _)) => (tab.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), ncol, op),
            Err(e) => (format!("operr({})", e.code), 0, 0),
        };
        let mut extra = String::new();
        if capture_vals && (e_conflict == SQLITE_CHANGESET_DATA || e_conflict == SQLITE_CHANGESET_CONFLICT) {
            let mut parts = Vec::new();
            for i in 0..ncol {
                parts.push(match l.sqlite3changeset_conflict(it, i) {
                    Ok(v) => fmt_val(l, v),
                    Err(e) => format!("e{}", e.code),
                });
            }
            let rc_oor = match l.sqlite3changeset_conflict(it, ncol) {
                Ok(_) => 0,
                Err(e) => e.code,
            };
            extra = format!(" c=[{}]:oor={rc_oor}", parts.join(","));
        }
        if capture_fk && e_conflict == SQLITE_CHANGESET_FOREIGN_KEY {
            let fk = match l.sqlite3changeset_fk_conflicts(it) {
                Ok(n) => (0, n),
                Err(e) => (e.code, -1),
            };
            extra.push_str(&format!(" fk=({},{})", fk.0, fk.1));
        }
        log.lock().unwrap().log.push(format!("{e_conflict}:{tname}:{op}{extra}"));
        match e_conflict {
            SQLITE_CHANGESET_CONFLICT => ins,
            SQLITE_CHANGESET_DATA => data,
            SQLITE_CHANGESET_NOTFOUND => nf,
            SQLITE_CHANGESET_CONSTRAINT => SQLITE_CHANGESET_OMIT,
            SQLITE_CHANGESET_FOREIGN_KEY => SQLITE_CHANGESET_OMIT,
            _ => SQLITE_CHANGESET_ABORT,
        }
    }))
}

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

fn make_out(out: Arc<Mutex<Vec<u8>>>, fail_on_call: Option<(usize, i32)>) -> Box<dyn Fn(&mut Library, &[u8]) -> i32 + Send + Sync> {
    let calls = Arc::new(Mutex::new(0usize));
    Box::new(move |_l: &mut Library, data: &[u8]| -> i32 {
        let mut c = calls.lock().unwrap();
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

fn record_cs(l: &mut Library, db: Handle<sqlite3>, sql: &str) -> Vec<u8> {
    let sess = l.sqlite3session_create(db, "main").unwrap();
    l.sqlite3session_attach(sess, None).unwrap();
    exec_ok(l, db, sql);
    let cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
    l.sqlite3session_delete(sess);
    cs
}

fn dump_iter(l: &mut Library, it: Handle<sqlite3_changeset_iter>) -> String {
    let mut entries = Vec::new();
    loop {
        match l.sqlite3changeset_next(it) {
            Ok(Step::Done) => break,
            Ok(Step::Row) => {}
            Err(e) => {
                entries.push(format!("next_err={}", e.code));
                break;
            }
        }
        let (tab, ncol, op, ind) = l.sqlite3changeset_op(it).unwrap();
        let tname = tab.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let pk_slice = l.sqlite3changeset_pk(it).unwrap().map(|s| s.to_vec()).unwrap_or_default();
        let mut old_v = Vec::new();
        let mut new_v = Vec::new();
        for i in 0..ncol {
            old_v.push(match l.sqlite3changeset_old(it, i) {
                Ok(v) => fmt_val(l, v),
                Err(e) => format!("e{}", e.code),
            });
            new_v.push(match l.sqlite3changeset_new(it, i) {
                Ok(v) => fmt_val(l, v),
                Err(e) => format!("e{}", e.code),
            });
        }
        entries.push(format!(
            "{tname}:op={op}:ind={ind}:pk={pk_slice:?}:old=[{}]:new=[{}]",
            old_v.join(","),
            new_v.join(",")
        ));
    }
    entries.sort();
    let fin = match l.sqlite3changeset_finalize(it) {
        Ok(()) => 0,
        Err(e) => e.code,
    };
    format!("fin={fin}:{}", entries.join(";"))
}

pub fn run(case: &str, _dir: &Path) -> Option<String> {
    let mut lib = Library::new();
    let l = &mut lib;
    let out = match case {
        "rebaser_concurrent_insert_omit_vs_replace" => {
            let mut parts = Vec::new();
            for (label, act) in [("omit", SQLITE_CHANGESET_OMIT), ("replace", SQLITE_CHANGESET_REPLACE)] {
                let db_a = open_mem(l);
                let db_b = open_mem(l);
                let db_target = open_mem(l);
                let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT); INSERT INTO t VALUES(1,'base');";
                exec_ok(l, db_a, schema);
                exec_ok(l, db_b, schema);
                exec_ok(l, db_target, schema);

                let mut cs_a = record_cs(l, db_a, "INSERT INTO t VALUES(2,'fromA'),(3,'onlyA');");
                let cs_b = record_cs(l, db_b, "INSERT INTO t VALUES(2,'fromB'),(4,'onlyB');");
                exec_ok(l, db_target, "INSERT INTO t VALUES(2,'fromB'),(4,'onlyB');");

                let log = Arc::new(Mutex::new(ConflictLog::default()));
                let r_v2 = l.sqlite3changeset_apply_v2(
                    db_target,
                    &mut cs_a,
                    None,
                    make_conflict_cb(act, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, false, false, log.clone()),
                    ChangesetApplyFlags(0),
                );
                let (rc, reb_blob) = match r_v2 {
                    Ok(opt) => (0, opt.unwrap_or_default()),
                    Err(e) => (e.code, Vec::new()),
                };
                let reb = l.sqlite3rebaser_create().unwrap();
                l.sqlite3rebaser_configure(reb, &reb_blob).unwrap();
                let mut rebased_b = l.sqlite3rebaser_rebase(reb, &cs_b).unwrap().unwrap_or_default();
                l.sqlite3rebaser_delete(reb);

                let db_replay = open_mem(l);
                exec_ok(l, db_replay, schema);
                let log2 = Arc::new(Mutex::new(ConflictLog::default()));
                let rc_a = l.sqlite3changeset_apply(
                    db_replay,
                    &mut cs_a,
                    None,
                    make_conflict_cb(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, false, false, log2.clone()),
                ).map(|_| 0).unwrap_or_else(|e| e.code);
                let rc_rb = l.sqlite3changeset_apply(
                    db_replay,
                    &mut rebased_b,
                    None,
                    make_conflict_cb(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, false, false, log2.clone()),
                ).map(|_| 0).unwrap_or_else(|e| e.code);
                let rows_t = fmt_rows(query_strs(l, db_target, "SELECT id, v FROM t ORDER BY id"));
                let rows_r = fmt_rows(query_strs(l, db_replay, "SELECT id, v FROM t ORDER BY id"));
                parts.push(format!(
                    "{label}:rc={rc},{rc_a},{rc_rb}:c={:?}:c2={:?}:t={rows_t}:r={rows_r}",
                    log.lock().unwrap().log,
                    log2.lock().unwrap().log
                ));
                l.sqlite3_close(db_a).unwrap();
                l.sqlite3_close(db_b).unwrap();
                l.sqlite3_close(db_target).unwrap();
                l.sqlite3_close(db_replay).unwrap();
            }
            parts.join(" | ")
        }
        "rebaser_concurrent_update_data_conflict" => {
            let mut parts = Vec::new();
            for (label, act) in [("omit", SQLITE_CHANGESET_OMIT), ("replace", SQLITE_CHANGESET_REPLACE)] {
                let db_a = open_mem(l);
                let db_b = open_mem(l);
                let db_t = open_mem(l);
                let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, a INT, b TEXT); INSERT INTO t VALUES(1,10,'x'),(2,20,'y');";
                exec_ok(l, db_a, schema);
                exec_ok(l, db_b, schema);
                exec_ok(l, db_t, schema);
                let mut cs_a = record_cs(l, db_a, "UPDATE t SET a=11, b='a1' WHERE id=1;");
                let cs_b = record_cs(l, db_b, "UPDATE t SET a=12, b='b1' WHERE id=1; UPDATE t SET b='b2' WHERE id=2;");
                exec_ok(l, db_t, "UPDATE t SET a=12, b='b1' WHERE id=1; UPDATE t SET b='b2' WHERE id=2;");

                let log = Arc::new(Mutex::new(ConflictLog::default()));
                let (rc, rblob) = match l.sqlite3changeset_apply_v2(
                    db_t,
                    &mut cs_a,
                    None,
                    make_conflict_cb(SQLITE_CHANGESET_ABORT, act, SQLITE_CHANGESET_ABORT, false, false, log),
                    ChangesetApplyFlags(0),
                ) {
                    Ok(opt) => (0, opt.unwrap_or_default()),
                    Err(e) => (e.code, Vec::new()),
                };
                let reb = l.sqlite3rebaser_create().unwrap();
                l.sqlite3rebaser_configure(reb, &rblob).unwrap();
                let mut rebased = l.sqlite3rebaser_rebase(reb, &cs_b).unwrap().unwrap_or_default();
                l.sqlite3rebaser_delete(reb);

                let it = l.sqlite3changeset_start(&mut rebased).unwrap();
                let dumped = dump_iter(l, it);
                parts.push(format!(
                    "{label}:rc={rc}:rows={}:iter=[{dumped}]",
                    fmt_rows(query_strs(l, db_t, "SELECT id,a,b FROM t ORDER BY id"))
                ));
                l.sqlite3_close(db_a).unwrap();
                l.sqlite3_close(db_b).unwrap();
                l.sqlite3_close(db_t).unwrap();
            }
            parts.join(" | ")
        }
        "rebaser_concurrent_delete_vs_update" => {
            let db_a = open_mem(l);
            let db_b = open_mem(l);
            let db_t = open_mem(l);
            let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT); INSERT INTO t VALUES(1,100),(2,200);";
            exec_ok(l, db_a, schema);
            exec_ok(l, db_b, schema);
            exec_ok(l, db_t, schema);
            let mut cs_a = record_cs(l, db_a, "DELETE FROM t WHERE id=1; UPDATE t SET v=201 WHERE id=2;");
            let cs_b = record_cs(l, db_b, "UPDATE t SET v=101 WHERE id=1; DELETE FROM t WHERE id=2;");
            exec_ok(l, db_t, "UPDATE t SET v=101 WHERE id=1; DELETE FROM t WHERE id=2;");

            let log = Arc::new(Mutex::new(ConflictLog::default()));
            let (rc, rblob) = match l.sqlite3changeset_apply_v2(
                db_t,
                &mut cs_a,
                None,
                make_conflict_cb(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_REPLACE, SQLITE_CHANGESET_OMIT, false, false, log.clone()),
                ChangesetApplyFlags(0),
            ) {
                Ok(opt) => (0, opt.unwrap_or_default()),
                Err(e) => (e.code, Vec::new()),
            };
            let reb = l.sqlite3rebaser_create().unwrap();
            l.sqlite3rebaser_configure(reb, &rblob).unwrap();
            let mut rebased = l.sqlite3rebaser_rebase(reb, &cs_b).unwrap().unwrap_or_default();
            l.sqlite3rebaser_delete(reb);

            let it = l.sqlite3changeset_start(&mut rebased).unwrap();
            let dumped = dump_iter(l, it);
            let rows = fmt_rows(query_strs(l, db_t, "SELECT id, v FROM t ORDER BY id"));
            l.sqlite3_close(db_a).unwrap();
            l.sqlite3_close(db_b).unwrap();
            l.sqlite3_close(db_t).unwrap();
            format!("rc={rc}:c={:?}:rows={rows}:iter=[{dumped}]", log.lock().unwrap().log)
        }
        "rebaser_rebase_strm_tiny_chunks" => {
            let db_a = open_mem(l);
            let db_b = open_mem(l);
            let db_t = open_mem(l);
            let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, x TEXT); INSERT INTO t VALUES(1,'a');";
            exec_ok(l, db_a, schema);
            exec_ok(l, db_b, schema);
            exec_ok(l, db_t, schema);
            let mut cs_a = record_cs(l, db_a, "UPDATE t SET x='A' WHERE id=1; INSERT INTO t VALUES(2,'A2');");
            let cs_b = record_cs(l, db_b, "UPDATE t SET x='B' WHERE id=1; INSERT INTO t VALUES(2,'B2');");
            exec_ok(l, db_t, "UPDATE t SET x='B' WHERE id=1; INSERT INTO t VALUES(2,'B2');");

            let log = Arc::new(Mutex::new(ConflictLog::default()));
            let rblob = l.sqlite3changeset_apply_v2(
                db_t,
                &mut cs_a,
                None,
                make_conflict_cb(SQLITE_CHANGESET_REPLACE, SQLITE_CHANGESET_OMIT, SQLITE_CHANGESET_ABORT, false, false, log),
                ChangesetApplyFlags(0),
            ).unwrap().unwrap();
            let reb = l.sqlite3rebaser_create().unwrap();
            l.sqlite3rebaser_configure(reb, &rblob).unwrap();
            let non_strm = l.sqlite3rebaser_rebase(reb, &cs_b).unwrap().unwrap_or_default();

            let sout1 = Arc::new(Mutex::new(Vec::new()));
            l.sqlite3rebaser_rebase_strm(reb, Some(make_in(cs_b.clone(), 1, None)), Some(make_out(sout1.clone(), None))).unwrap();

            let sout3 = Arc::new(Mutex::new(Vec::new()));
            l.sqlite3rebaser_rebase_strm(reb, Some(make_in(cs_b, 3, None)), Some(make_out(sout3.clone(), None))).unwrap();

            l.sqlite3rebaser_delete(reb);
            l.sqlite3_close(db_a).unwrap();
            l.sqlite3_close(db_b).unwrap();
            l.sqlite3_close(db_t).unwrap();
            format!(
                "eq1={} eq3={} len={} hash={:x}",
                non_strm == *sout1.lock().unwrap(),
                non_strm == *sout3.lock().unwrap(),
                non_strm.len(),
                fnv1a(&non_strm)
            )
        }
        "rebaser_rebase_strm_io_errors" => {
            let db_a = open_mem(l);
            let db_b = open_mem(l);
            let db_t = open_mem(l);
            let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, x TEXT); INSERT INTO t VALUES(1,'a');";
            exec_ok(l, db_a, schema);
            exec_ok(l, db_b, schema);
            exec_ok(l, db_t, schema);
            let mut cs_a = record_cs(l, db_a, "UPDATE t SET x='A' WHERE id=1;");
            let cs_b = record_cs(l, db_b, "UPDATE t SET x='B' WHERE id=1;");
            exec_ok(l, db_t, "UPDATE t SET x='B' WHERE id=1;");
            let log = Arc::new(Mutex::new(ConflictLog::default()));
            let rblob = l.sqlite3changeset_apply_v2(
                db_t,
                &mut cs_a,
                None,
                make_conflict_cb(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_OMIT, SQLITE_CHANGESET_ABORT, false, false, log),
                ChangesetApplyFlags(0),
            ).unwrap().unwrap();
            let reb = l.sqlite3rebaser_create().unwrap();
            l.sqlite3rebaser_configure(reb, &rblob).unwrap();

            let sout_ok = Arc::new(Mutex::new(Vec::new()));
            let rc_in = l.sqlite3rebaser_rebase_strm(
                reb,
                Some(make_in(cs_b.clone(), 2, Some((4, SQLITE_IOERR_READ)))),
                Some(make_out(sout_ok, None)),
            ).map(|_| 0).unwrap_or_else(|e| e.code);

            let sout_err = Arc::new(Mutex::new(Vec::new()));
            let rc_out = l.sqlite3rebaser_rebase_strm(
                reb,
                Some(make_in(cs_b, 2, None)),
                Some(make_out(sout_err, Some((1, SQLITE_IOERR_WRITE)))),
            ).map(|_| 0).unwrap_or_else(|e| e.code);

            l.sqlite3rebaser_delete(reb);
            l.sqlite3_close(db_a).unwrap();
            l.sqlite3_close(db_b).unwrap();
            l.sqlite3_close(db_t).unwrap();
            format!("rc_in={rc_in} rc_out={rc_out}")
        }
        "rebaser_multiple_rebases_same_instance" => {
            let db_a = open_mem(l);
            let db_b = open_mem(l);
            let db_t = open_mem(l);
            let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT); INSERT INTO t VALUES(1,1),(2,2);";
            exec_ok(l, db_a, schema);
            exec_ok(l, db_b, schema);
            exec_ok(l, db_t, schema);
            let mut cs_a = record_cs(l, db_a, "UPDATE t SET v=10 WHERE id=1;");
            let cs_b1 = record_cs(l, db_b, "UPDATE t SET v=20 WHERE id=1;");
            let cs_b2 = record_cs(l, db_b, "UPDATE t SET v=22 WHERE id=2;");
            exec_ok(l, db_t, "UPDATE t SET v=20 WHERE id=1;");
            let log = Arc::new(Mutex::new(ConflictLog::default()));
            let rblob = l.sqlite3changeset_apply_v2(
                db_t,
                &mut cs_a,
                None,
                make_conflict_cb(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_REPLACE, SQLITE_CHANGESET_ABORT, false, false, log),
                ChangesetApplyFlags(0),
            ).unwrap().unwrap();
            let reb = l.sqlite3rebaser_create().unwrap();
            l.sqlite3rebaser_configure(reb, &rblob).unwrap();
            let mut r1 = Vec::new();
            for cs in [&cs_b1, &cs_b2] {
                let v = l.sqlite3rebaser_rebase(reb, cs).unwrap().unwrap_or_default();
                r1.push(format!("{}:{:x}", v.len(), fnv1a(&v)));
            }
            l.sqlite3rebaser_delete(reb);
            l.sqlite3_close(db_a).unwrap();
            l.sqlite3_close(db_b).unwrap();
            l.sqlite3_close(db_t).unwrap();
            r1.join(",")
        }
        "rebaser_empty_rebase_and_noop" => {
            let db_a = open_mem(l);
            let db_t = open_mem(l);
            let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT);";
            exec_ok(l, db_a, schema);
            exec_ok(l, db_t, schema);
            let mut cs_a = record_cs(l, db_a, "INSERT INTO t VALUES(1,1);");
            let log = Arc::new(Mutex::new(ConflictLog::default()));
            let r = l.sqlite3changeset_apply_v2(
                db_t,
                &mut cs_a,
                None,
                make_conflict_cb(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, false, false, log),
                ChangesetApplyFlags(0),
            );
            let (rc, none_rebase) = match r {
                Ok(None) => (0, true),
                Ok(Some(_)) => (0, false),
                Err(e) => (e.code, false),
            };
            let reb = l.sqlite3rebaser_create().unwrap();
            let rc_cfg_empty = l.sqlite3rebaser_configure(reb, &[]).map(|_| 0).unwrap_or_else(|e| e.code);
            let (rc_reb_empty, ol) = match l.sqlite3rebaser_rebase(reb, &[]) {
                Ok(Some(v)) => (0, v.len() as i32),
                Ok(None) => (0, 0),
                Err(e) => (e.code, -1),
            };
            l.sqlite3rebaser_delete(reb);
            l.sqlite3_close(db_a).unwrap();
            l.sqlite3_close(db_t).unwrap();
            format!("rc={rc} none={none_rebase} cfg0={rc_cfg_empty} reb0={rc_reb_empty} ol={ol}")
        }
        "session_table_filter_selective" => {
            let db = open_mem(l);
            exec_ok(l, db, "CREATE TABLE t1(id INTEGER PRIMARY KEY, x); CREATE TABLE t2(id INTEGER PRIMARY KEY, x);");
            let sess = l.sqlite3session_create(db, "main").unwrap();
            l.sqlite3session_table_filter(sess, Some(Box::new(|_l: &mut Library, z: Option<&CStr>| {
                i32::from(z.map(|s| s.to_bytes() == b"t1").unwrap_or(false))
            })));
            exec_ok(l, db, "INSERT INTO t1 VALUES(1,'a'); INSERT INTO t2 VALUES(2,'b');");
            let mut cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);
            let it = l.sqlite3changeset_start(&mut cs).unwrap();
            let d = dump_iter(l, it);
            l.sqlite3_close(db).unwrap();
            d
        }
        "session_enable_disable_isempty_memory" => {
            let db = open_mem(l);
            exec_ok(l, db, "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);");
            let sess = l.sqlite3session_create(db, "main").unwrap();
            l.sqlite3session_attach(sess, None).unwrap();
            let e0 = l.sqlite3session_enable(sess, -1);
            let empty0 = l.sqlite3session_isempty(sess);
            let e1 = l.sqlite3session_enable(sess, 0);
            exec_ok(l, db, "INSERT INTO t VALUES(1,'ignored');");
            let empty1 = l.sqlite3session_isempty(sess);
            let e2 = l.sqlite3session_enable(sess, 1);
            exec_ok(l, db, "INSERT INTO t VALUES(2,'kept');");
            let empty2 = l.sqlite3session_isempty(sess);
            let mem2 = l.sqlite3session_memory_used(sess);
            exec_ok(l, db, "DELETE FROM t WHERE id=2;");
            let empty_after_cancel = l.sqlite3session_isempty(sess);
            let cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);
            l.sqlite3_close(db).unwrap();
            format!("en={e0},{e1},{e2} empty={empty0},{empty1},{empty2},{empty_after_cancel} mem_pos={} cs_len={}", mem2 > 0, cs.len())
        }
        "session_indirect_and_triggers" => {
            let db = open_mem(l);
            exec_ok(l, db, "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT); CREATE TABLE log(id INTEGER PRIMARY KEY, v INT);
                CREATE TRIGGER tr AFTER INSERT ON t BEGIN INSERT INTO log VALUES(new.id+100, new.v); END;");
            let sess = l.sqlite3session_create(db, "main").unwrap();
            l.sqlite3session_attach(sess, None).unwrap();
            let i0 = l.sqlite3session_indirect(sess, -1);
            exec_ok(l, db, "INSERT INTO t VALUES(1,10);");
            let i1 = l.sqlite3session_indirect(sess, 1);
            exec_ok(l, db, "INSERT INTO t VALUES(2,20);");
            let i2 = l.sqlite3session_indirect(sess, 0);
            let mut cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);
            let it = l.sqlite3changeset_start(&mut cs).unwrap();
            let d = dump_iter(l, it);
            l.sqlite3_close(db).unwrap();
            format!("ind={i0},{i1},{i2} {d}")
        }
        "session_object_config_size_and_rowid" => {
            let db = open_mem(l);
            exec_ok(l, db, "CREATE TABLE nopk(a INT, b TEXT); INSERT INTO nopk VALUES(1,'init');");
            let sess = l.sqlite3session_create(db, "main").unwrap();
            let mut one = 1i32.to_ne_bytes();
            let rc_sz = l.sqlite3session_object_config(sess, SessionObjectConfig(SQLITE_SESSION_OBJCONFIG_SIZE), &mut one).map(|_| 0).unwrap_or_else(|e| e.code);
            let mut one2 = 1i32.to_ne_bytes();
            let rc_rw = l.sqlite3session_object_config(sess, SessionObjectConfig(SQLITE_SESSION_OBJCONFIG_ROWID), &mut one2).map(|_| 0).unwrap_or_else(|e| e.code);
            l.sqlite3session_attach(sess, None).unwrap();
            let sz0 = l.sqlite3session_changeset_size(sess);
            exec_ok(l, db, "INSERT INTO nopk VALUES(2,'added'); UPDATE nopk SET b='upd' WHERE a=1;");
            let sz1 = l.sqlite3session_changeset_size(sess);
            let mut cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);

            let db2 = open_mem(l);
            exec_ok(l, db2, "CREATE TABLE nopk(a INT, b TEXT); INSERT INTO nopk VALUES(1,'init');");
            let log = Arc::new(Mutex::new(ConflictLog::default()));
            let rc_app = l.sqlite3changeset_apply(
                db2,
                &mut cs,
                None,
                make_conflict_cb(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, false, false, log),
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            let rows2 = fmt_rows(query_strs(l, db2, "SELECT rowid, a, b FROM nopk ORDER BY rowid"));
            l.sqlite3_close(db).unwrap();
            l.sqlite3_close(db2).unwrap();
            format!("rc={rc_sz},{rc_rw},{rc_app} sz0={sz0} bound_ok={} rows={rows2}", sz1 >= cs.len() as i64)
        }
        "session_diff_tables_and_errors" => {
            let db = open_mem(l);
            exec_ok(l, db, "ATTACH ':memory:' AS fromdb;
                CREATE TABLE main.t(id INTEGER PRIMARY KEY, v TEXT);
                CREATE TABLE fromdb.t(id INTEGER PRIMARY KEY, v TEXT);
                INSERT INTO main.t VALUES(1,'same'),(2,'updated'),(4,'inserted');
                INSERT INTO fromdb.t VALUES(1,'same'),(2,'old'),(3,'deleted');
                CREATE TABLE main.bad(id INTEGER PRIMARY KEY, a INT);
                CREATE TABLE fromdb.bad(id INTEGER PRIMARY KEY, a INT, b INT);");
            let sess = l.sqlite3session_create(db, "main").unwrap();
            let rc_ok = l.sqlite3session_diff(sess, "fromdb", "t").map(|_| 0).unwrap_or_else(|e| e.code);
            let rc_noop = l.sqlite3session_diff(sess, "fromdb", "missing_tbl").map(|_| 0).unwrap_or_else(|e| e.code);
            let (rc_bad, msg_bad) = match l.sqlite3session_diff(sess, "fromdb", "bad") {
                Ok(()) => (0, None),
                Err(e) => (e.code, e.message),
            };
            let rc_nodb = l.sqlite3session_diff(sess, "nosuchdb", "t").map(|_| 0).unwrap_or_else(|e| e.code);
            let mut cs = l.sqlite3session_changeset(sess).unwrap().unwrap_or_default();
            l.sqlite3session_delete(sess);

            let db_from = open_mem(l);
            exec_ok(l, db_from, "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT); INSERT INTO t VALUES(1,'same'),(2,'old'),(3,'deleted');");
            let log = Arc::new(Mutex::new(ConflictLog::default()));
            l.sqlite3changeset_apply(
                db_from,
                &mut cs,
                None,
                make_conflict_cb(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, false, false, log),
            ).unwrap();
            let rows_m = fmt_rows(query_strs(l, db, "SELECT id, v FROM main.t ORDER BY id"));
            let rows_f = fmt_rows(query_strs(l, db_from, "SELECT id, v FROM t ORDER BY id"));
            l.sqlite3_close(db).unwrap();
            l.sqlite3_close(db_from).unwrap();
            format!("rc={rc_ok},{rc_noop},{rc_bad}({msg_bad:?}),{rc_nodb} eq={}", rows_m == rows_f)
        }
        "changeset_iter_op_pk_old_new_conflict" => {
            let db_a = open_mem(l);
            let db_b = open_mem(l);
            let schema = "CREATE TABLE t(a INT, b TEXT, c REAL, PRIMARY KEY(b, a)) WITHOUT ROWID; INSERT INTO t VALUES(1,'k1',1.5),(2,'k2',2.5);";
            exec_ok(l, db_a, schema);
            exec_ok(l, db_b, schema);
            let mut cs = record_cs(l, db_a, "INSERT INTO t VALUES(3,'k3',3.5); UPDATE t SET c=9.5 WHERE b='k1'; DELETE FROM t WHERE b='k2';");
            let it = l.sqlite3changeset_start(&mut cs).unwrap();
            let dumped = dump_iter(l, it);

            exec_ok(l, db_b, "INSERT INTO t VALUES(3,'k3',99.0); UPDATE t SET c=88.0 WHERE b='k1';");
            let log = Arc::new(Mutex::new(ConflictLog::default()));
            let rc = l.sqlite3changeset_apply(
                db_b,
                &mut cs,
                None,
                make_conflict_cb(SQLITE_CHANGESET_OMIT, SQLITE_CHANGESET_OMIT, SQLITE_CHANGESET_OMIT, true, false, log.clone()),
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            l.sqlite3_close(db_a).unwrap();
            l.sqlite3_close(db_b).unwrap();
            format!("rc={rc} c={:?} iter=[{dumped}]", log.lock().unwrap().log)
        }
        "changeset_fk_conflicts_and_flags" => {
            let db_a = open_mem(l);
            let db_b = open_mem(l);
            let schema = "PRAGMA foreign_keys=ON;
                CREATE TABLE p(id INTEGER PRIMARY KEY);
                CREATE TABLE c(id INTEGER PRIMARY KEY, pid INT REFERENCES p(id));
                INSERT INTO p VALUES(1),(2); INSERT INTO c VALUES(10,1);";
            exec_ok(l, db_a, schema);
            exec_ok(l, db_b, schema);
            let mut cs = record_cs(l, db_a, "DELETE FROM c WHERE id=10; DELETE FROM p WHERE id=1;");
            exec_ok(l, db_b, "INSERT INTO c VALUES(11,1);");
            let log = Arc::new(Mutex::new(ConflictLog::default()));
            let rc = l.sqlite3changeset_apply_v2(
                db_b,
                &mut cs,
                None,
                make_conflict_cb(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, false, true, log.clone()),
                ChangesetApplyFlags(SQLITE_CHANGESETAPPLY_NOSAVEPOINT),
            ).map(|_| 0).unwrap_or_else(|e| e.code);

            let db_c = open_mem(l);
            exec_ok(l, db_c, "PRAGMA foreign_keys=ON; CREATE TABLE p(id INTEGER PRIMARY KEY); CREATE TABLE c(id INTEGER PRIMARY KEY, pid INT REFERENCES p(id)); INSERT INTO p VALUES(2);");
            let log_inv = Arc::new(Mutex::new(ConflictLog::default()));
            let rc_inv = l.sqlite3changeset_apply_v2(
                db_c,
                &mut cs,
                None,
                make_conflict_cb(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, false, false, log_inv),
                ChangesetApplyFlags(SQLITE_CHANGESETAPPLY_INVERT | SQLITE_CHANGESETAPPLY_IGNORENOOP),
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            let rows_c = fmt_rows(query_strs(l, db_c, "SELECT id, pid FROM c ORDER BY id"));
            l.sqlite3_close(db_a).unwrap();
            l.sqlite3_close(db_b).unwrap();
            l.sqlite3_close(db_c).unwrap();
            format!("rc={rc} c={:?} rc_inv={rc_inv} rows_c={rows_c}", log.lock().unwrap().log)
        }
        "changeset_apply_v3_per_change_filter" => {
            let db_a = open_mem(l);
            let db_b = open_mem(l);
            let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);";
            exec_ok(l, db_a, schema);
            exec_ok(l, db_b, schema);
            let mut cs = record_cs(l, db_a, "INSERT INTO t VALUES(1,'a'),(2,'b'),(3,'c'),(4,'d');");
            let log = Arc::new(Mutex::new(ConflictLog::default()));
            let rc = l.sqlite3changeset_apply_v3(
                db_b,
                &mut cs,
                Some(Box::new(|l: &mut Library, it_opt: Option<Handle<sqlite3_changeset_iter>>| {
                    let it = it_opt.unwrap();
                    if let Ok(Some(v)) = l.sqlite3changeset_new(it, 0) {
                        return i32::from(l.sqlite3_value_int64(v) % 2 == 0);
                    }
                    1
                })),
                make_conflict_cb(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, false, false, log),
                ChangesetApplyFlags(0),
            ).map(|_| 0).unwrap_or_else(|e| e.code);
            let rows = fmt_rows(query_strs(l, db_b, "SELECT id, v FROM t ORDER BY id"));
            l.sqlite3_close(db_a).unwrap();
            l.sqlite3_close(db_b).unwrap();
            format!("rc={rc} rows={rows}")
        }
        "changeset_start_v2_invert_flag" => {
            let db_a = open_mem(l);
            exec_ok(l, db_a, "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT); INSERT INTO t VALUES(1,'old');");
            let mut cs = record_cs(l, db_a, "INSERT INTO t VALUES(2,'ins'); UPDATE t SET v='new' WHERE id=1;");
            let it1 = l.sqlite3changeset_start_v2(&mut cs, ChangesetStartFlags(SQLITE_CHANGESETSTART_INVERT)).unwrap();
            let d1 = dump_iter(l, it1);
            let mut inv = l.sqlite3changeset_invert(&cs).unwrap().unwrap_or_default();
            let it2 = l.sqlite3changeset_start(&mut inv).unwrap();
            let d2 = dump_iter(l, it2);
            l.sqlite3_close(db_a).unwrap();
            format!("eq={} d1=[{d1}]", d1 == d2)
        }
        "changegroup_schema_and_add_change" => {
            let db1 = open_mem(l);
            let db2 = open_mem(l);
            exec_ok(l, db1, "CREATE TABLE t(id INTEGER PRIMARY KEY, a INT);");
            exec_ok(l, db2, "CREATE TABLE t(id INTEGER PRIMARY KEY, a INT, b TEXT DEFAULT 'def');");
            let mut cs1 = record_cs(l, db1, "INSERT INTO t VALUES(1,10);");
            let mut cs2 = record_cs(l, db2, "INSERT INTO t VALUES(2,20,'custom'); UPDATE t SET b='u' WHERE id=1;");
            let cg = l.sqlite3changegroup_new().unwrap();
            l.sqlite3changegroup_schema(cg, db2, "main").unwrap();
            l.sqlite3changegroup_add(cg, &mut cs1).unwrap();
            let it = l.sqlite3changeset_start(&mut cs2).unwrap();
            let mut added = 0;
            while l.sqlite3changeset_next(it).unwrap() == Step::Row {
                let (_, _, op, _) = l.sqlite3changeset_op(it).unwrap();
                if op == SQLITE_INSERT {
                    l.sqlite3changegroup_add_change(cg, it).unwrap();
                    added += 1;
                }
            }
            l.sqlite3changeset_finalize(it).unwrap();
            let mut combined = l.sqlite3changegroup_output(cg).unwrap().unwrap_or_default();
            l.sqlite3changegroup_delete(cg);

            let db_target = open_mem(l);
            exec_ok(l, db_target, "CREATE TABLE t(id INTEGER PRIMARY KEY, a INT, b TEXT DEFAULT 'def');");
            let log = Arc::new(Mutex::new(ConflictLog::default()));
            l.sqlite3changeset_apply(
                db_target,
                &mut combined,
                None,
                make_conflict_cb(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, false, false, log),
            ).unwrap();
            let rows = fmt_rows(query_strs(l, db_target, "SELECT id, a, b FROM t ORDER BY id"));
            l.sqlite3_close(db1).unwrap();
            l.sqlite3_close(db2).unwrap();
            l.sqlite3_close(db_target).unwrap();
            format!("added={added} rows={rows}")
        }
        "changegroup_manual_change_builders_and_config" => {
            let db = open_mem(l);
            exec_ok(l, db, "CREATE TABLE t(id INTEGER PRIMARY KEY, i INT, r REAL, s TEXT, b BLOB, n INT);");
            let cg = l.sqlite3changegroup_new().unwrap();
            let mut ps_flag = 1i32.to_ne_bytes();
            let rc_cfg = l.sqlite3changegroup_config(cg, ChangegroupConfig(SQLITE_CHANGEGROUP_CONFIG_PATCHSET), &mut ps_flag).map(|_| 0).unwrap_or_else(|e| e.code);
            let ps_val = i32::from_ne_bytes(ps_flag);
            let (rc_no_schema, msg_no_schema) = match l.sqlite3changegroup_change_begin(cg, ChangeOp(SQLITE_INSERT), "t", 0) {
                Ok(()) => (0, None),
                Err(e) => (e.code, e.message),
            };
            l.sqlite3changegroup_schema(cg, db, "main").unwrap();
            l.sqlite3changegroup_change_begin(cg, ChangeOp(SQLITE_INSERT), "t", 0).unwrap();
            l.sqlite3changegroup_change_int64(cg, 1, 0, 99).unwrap();
            l.sqlite3changegroup_change_finish(cg, 1).unwrap();

            l.sqlite3changegroup_change_begin(cg, ChangeOp(SQLITE_INSERT), "t", 1).unwrap();
            l.sqlite3changegroup_change_int64(cg, 1, 0, 1).unwrap();
            l.sqlite3changegroup_change_int64(cg, 1, 1, 42).unwrap();
            l.sqlite3changegroup_change_double(cg, 1, 2, 3.25).unwrap();
            l.sqlite3changegroup_change_text(cg, 1, 3, b"hello").unwrap();
            l.sqlite3changegroup_change_blob(cg, 1, 4, &[0xde, 0xad, 0xbe, 0xef]).unwrap();
            l.sqlite3changegroup_change_null(cg, 1, 5).unwrap();
            l.sqlite3changegroup_change_finish(cg, 0).unwrap();

            let mut cs = l.sqlite3changegroup_output(cg).unwrap().unwrap_or_default();
            l.sqlite3changegroup_delete(cg);
            let log = Arc::new(Mutex::new(ConflictLog::default()));
            l.sqlite3changeset_apply(
                db,
                &mut cs,
                None,
                make_conflict_cb(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, false, false, log),
            ).unwrap();
            let rows = fmt_rows(query_strs(l, db, "SELECT id, i, r, s, b, n FROM t"));
            l.sqlite3_close(db).unwrap();
            format!("rc_cfg={rc_cfg}:{ps_val} rc_no_schema={rc_no_schema}({msg_no_schema:?}) rows={rows}")
        }
        _ => return None,
    };
    Some(out)
}
