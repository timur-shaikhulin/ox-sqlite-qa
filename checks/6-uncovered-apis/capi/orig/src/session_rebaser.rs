use crate::c_ext::*;
use crate::util::*;
use libsqlite3_sys::*;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr::{null, null_mut};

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

struct ConflictCtx {
    action_insert: c_int,
    action_data: c_int,
    action_notfound: c_int,
    log: Vec<String>,
    capture_conflict_vals: bool,
    capture_fk: bool,
}

impl ConflictCtx {
    fn new(ins: c_int, data: c_int, nf: c_int) -> Self {
        Self {
            action_insert: ins,
            action_data: data,
            action_notfound: nf,
            log: Vec::new(),
            capture_conflict_vals: false,
            capture_fk: false,
        }
    }
}

unsafe extern "C" fn conflict_cb(
    ctx: *mut c_void,
    e_conflict: c_int,
    it: *mut sqlite3_changeset_iter,
) -> c_int {
    let st = &mut *(ctx as *mut ConflictCtx);
    let mut tab: *const c_char = null();
    let mut ncol: c_int = 0;
    let mut op: c_int = 0;
    let mut ind: c_int = 0;
    let rc_op = sqlite3changeset_op(it, &mut tab, &mut ncol, &mut op, &mut ind);
    let tname = if rc_op == SQLITE_OK {
        cstr_opt(tab).unwrap_or_default()
    } else {
        format!("operr({rc_op})")
    };
    let mut extra = String::new();
    if st.capture_conflict_vals
        && (e_conflict == SQLITE_CHANGESET_DATA || e_conflict == SQLITE_CHANGESET_CONFLICT)
    {
        let mut parts = Vec::new();
        for i in 0..ncol {
            let mut v: *mut sqlite3_value = null_mut();
            let rc = sqlite3changeset_conflict(it, i, &mut v);
            parts.push(if rc == SQLITE_OK { fmt_val(v) } else { format!("e{rc}") });
        }
        let mut v_oor: *mut sqlite3_value = null_mut();
        let rc_oor = sqlite3changeset_conflict(it, ncol, &mut v_oor);
        extra = format!(" c=[{}]:oor={rc_oor}", parts.join(","));
    }
    if st.capture_fk && e_conflict == SQLITE_CHANGESET_FOREIGN_KEY {
        let mut fk_n: c_int = -1;
        let rc_fk = sqlite3changeset_fk_conflicts(it, &mut fk_n);
        extra.push_str(&format!(" fk=({rc_fk},{fk_n})"));
    }
    st.log.push(format!("{e_conflict}:{tname}:{op}{extra}"));
    match e_conflict {
        SQLITE_CHANGESET_CONFLICT => st.action_insert,
        SQLITE_CHANGESET_DATA => st.action_data,
        SQLITE_CHANGESET_NOTFOUND => st.action_notfound,
        SQLITE_CHANGESET_CONSTRAINT => SQLITE_CHANGESET_OMIT,
        SQLITE_CHANGESET_FOREIGN_KEY => SQLITE_CHANGESET_OMIT,
        _ => SQLITE_CHANGESET_ABORT,
    }
}

unsafe extern "C" fn filter_t1_only(_ctx: *mut c_void, z_tab: *const c_char) -> c_int {
    let s = cstr_opt(z_tab).unwrap_or_default();
    i32::from(s == "t1")
}

struct StrmIn<'a> {
    data: &'a [u8],
    pos: usize,
    chunk: usize,
    fail_after: Option<(usize, c_int)>,
}

unsafe extern "C" fn x_in(p_in: *mut c_void, p_data: *mut c_void, pn_data: *mut c_int) -> c_int {
    let st = &mut *(p_in as *mut StrmIn<'_>);
    if let Some((limit, code)) = st.fail_after {
        if st.pos >= limit {
            return code;
        }
    }
    let cap = (*pn_data).max(0) as usize;
    let rem = st.data.len().saturating_sub(st.pos);
    let n = rem.min(cap).min(st.chunk);
    if n > 0 {
        std::ptr::copy_nonoverlapping(st.data[st.pos..].as_ptr(), p_data.cast::<u8>(), n);
        st.pos += n;
    }
    *pn_data = n as c_int;
    SQLITE_OK
}

struct StrmOut {
    buf: Vec<u8>,
    calls: usize,
    fail_on_call: Option<(usize, c_int)>,
}

unsafe extern "C" fn x_out(p_out: *mut c_void, p_data: *const c_void, n_data: c_int) -> c_int {
    let st = &mut *(p_out as *mut StrmOut);
    st.calls += 1;
    if let Some((target, code)) = st.fail_on_call {
        if st.calls >= target {
            return code;
        }
    }
    if n_data > 0 && !p_data.is_null() {
        let s = std::slice::from_raw_parts(p_data.cast::<u8>(), n_data as usize);
        st.buf.extend_from_slice(s);
    }
    SQLITE_OK
}

unsafe fn record_cs(db: *mut sqlite3, sql: &str) -> Vec<u8> {
    let mut sess: *mut sqlite3_session = null_mut();
    assert_eq!(sqlite3session_create(db, c"main".as_ptr(), &mut sess), SQLITE_OK);
    assert_eq!(sqlite3session_attach(sess, null()), SQLITE_OK);
    exec_ok(db, sql);
    let mut n: c_int = 0;
    let mut p: *mut c_void = null_mut();
    assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
    let out = if p.is_null() {
        Vec::new()
    } else {
        let v = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
        sqlite3_free(p);
        v
    };
    sqlite3session_delete(sess);
    out
}

unsafe fn dump_iter(it: *mut sqlite3_changeset_iter) -> String {
    let mut entries = Vec::new();
    loop {
        let s = sqlite3changeset_next(it);
        if s == SQLITE_DONE {
            break;
        }
        if s != SQLITE_ROW {
            entries.push(format!("next_err={s}"));
            break;
        }
        let mut tab: *const c_char = null();
        let mut ncol: c_int = 0;
        let mut op: c_int = 0;
        let mut ind: c_int = 0;
        assert_eq!(sqlite3changeset_op(it, &mut tab, &mut ncol, &mut op, &mut ind), SQLITE_OK);
        let tname = cstr_opt(tab).unwrap_or_default();
        let mut pab: *mut u8 = null_mut();
        let mut pk_n: c_int = 0;
        assert_eq!(sqlite3changeset_pk(it, &mut pab, &mut pk_n), SQLITE_OK);
        let pk_slice = if pab.is_null() {
            Vec::new()
        } else {
            std::slice::from_raw_parts(pab, pk_n as usize).to_vec()
        };
        let mut old_v = Vec::new();
        let mut new_v = Vec::new();
        for i in 0..ncol {
            let mut ov: *mut sqlite3_value = null_mut();
            let rco = sqlite3changeset_old(it, i, &mut ov);
            old_v.push(if rco == SQLITE_OK { fmt_val(ov) } else { format!("e{rco}") });
            let mut nv: *mut sqlite3_value = null_mut();
            let rcn = sqlite3changeset_new(it, i, &mut nv);
            new_v.push(if rcn == SQLITE_OK { fmt_val(nv) } else { format!("e{rcn}") });
        }
        entries.push(format!(
            "{tname}:op={op}:ind={ind}:pk={pk_slice:?}:old=[{}]:new=[{}]",
            old_v.join(","),
            new_v.join(",")
        ));
    }
    entries.sort();
    let fin = sqlite3changeset_finalize(it);
    format!("fin={fin}:{}", entries.join(";"))
}

pub fn run(case: &str, _dir: &Path) -> Option<String> {
    unsafe { run_inner(case) }
}

unsafe fn run_inner(case: &str) -> Option<String> {
    let out = match case {
        "rebaser_concurrent_insert_omit_vs_replace" => {
            let mut parts = Vec::new();
            for (label, act) in [("omit", SQLITE_CHANGESET_OMIT), ("replace", SQLITE_CHANGESET_REPLACE)] {
                let db_a = open_mem();
                let db_b = open_mem();
                let db_target = open_mem();
                let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT); INSERT INTO t VALUES(1,'base');";
                exec_ok(db_a, schema);
                exec_ok(db_b, schema);
                exec_ok(db_target, schema);

                let mut cs_a = record_cs(db_a, "INSERT INTO t VALUES(2,'fromA'),(3,'onlyA');");
                let cs_b = record_cs(db_b, "INSERT INTO t VALUES(2,'fromB'),(4,'onlyB');");
                // target already received B first; now apply A with v2 to get rebase data
                exec_ok(db_target, "INSERT INTO t VALUES(2,'fromB'),(4,'onlyB');");
                let mut ctx = ConflictCtx::new(act, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT);
                let mut reb_ptr: *mut c_void = null_mut();
                let mut reb_len: c_int = 0;
                let rc = sqlite3changeset_apply_v2(
                    db_target,
                    cs_a.len() as c_int,
                    cs_a.as_mut_ptr().cast(),
                    None,
                    Some(conflict_cb),
                    (&mut ctx as *mut ConflictCtx).cast(),
                    &mut reb_ptr,
                    &mut reb_len,
                    0,
                );
                let reb_blob = if reb_ptr.is_null() {
                    Vec::new()
                } else {
                    let v = std::slice::from_raw_parts(reb_ptr.cast::<u8>(), reb_len as usize).to_vec();
                    sqlite3_free(reb_ptr);
                    v
                };

                let mut reb: *mut sqlite3_rebaser = null_mut();
                assert_eq!(sqlite3rebaser_create(&mut reb), SQLITE_OK);
                assert_eq!(sqlite3rebaser_configure(reb, reb_blob.len() as c_int, reb_blob.as_ptr().cast()), SQLITE_OK);
                let mut out_ptr: *mut c_void = null_mut();
                let mut out_len: c_int = 0;
                assert_eq!(sqlite3rebaser_rebase(reb, cs_b.len() as c_int, cs_b.as_ptr().cast(), &mut out_len, &mut out_ptr), SQLITE_OK);
                let mut rebased_b = if out_ptr.is_null() {
                    Vec::new()
                } else {
                    let v = std::slice::from_raw_parts(out_ptr.cast::<u8>(), out_len as usize).to_vec();
                    sqlite3_free(out_ptr);
                    v
                };
                sqlite3rebaser_delete(reb);

                // Apply rebased B onto a fresh replica that has A applied
                let db_replay = open_mem();
                exec_ok(db_replay, schema);
                let mut ctx2 = ConflictCtx::new(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT);
                let rc_a = sqlite3changeset_apply(db_replay, cs_a.len() as c_int, cs_a.as_mut_ptr().cast(), None, Some(conflict_cb), (&mut ctx2 as *mut ConflictCtx).cast());
                let rc_rb = sqlite3changeset_apply(db_replay, rebased_b.len() as c_int, rebased_b.as_mut_ptr().cast(), None, Some(conflict_cb), (&mut ctx2 as *mut ConflictCtx).cast());
                let rows_t = fmt_rows(query_strs(db_target, "SELECT id, v FROM t ORDER BY id"));
                let rows_r = fmt_rows(query_strs(db_replay, "SELECT id, v FROM t ORDER BY id"));
                parts.push(format!("{label}:rc={rc},{rc_a},{rc_rb}:c={:?}:c2={:?}:t={rows_t}:r={rows_r}", ctx.log, ctx2.log));
                sqlite3_close(db_a);
                sqlite3_close(db_b);
                sqlite3_close(db_target);
                sqlite3_close(db_replay);
            }
            parts.join(" | ")
        }
        "rebaser_concurrent_update_data_conflict" => {
            let mut parts = Vec::new();
            for (label, act) in [("omit", SQLITE_CHANGESET_OMIT), ("replace", SQLITE_CHANGESET_REPLACE)] {
                let db_a = open_mem();
                let db_b = open_mem();
                let db_t = open_mem();
                let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, a INT, b TEXT); INSERT INTO t VALUES(1,10,'x'),(2,20,'y');";
                exec_ok(db_a, schema);
                exec_ok(db_b, schema);
                exec_ok(db_t, schema);
                let mut cs_a = record_cs(db_a, "UPDATE t SET a=11, b='a1' WHERE id=1;");
                let cs_b = record_cs(db_b, "UPDATE t SET a=12, b='b1' WHERE id=1; UPDATE t SET b='b2' WHERE id=2;");
                exec_ok(db_t, "UPDATE t SET a=12, b='b1' WHERE id=1; UPDATE t SET b='b2' WHERE id=2;");

                let mut ctx = ConflictCtx::new(SQLITE_CHANGESET_ABORT, act, SQLITE_CHANGESET_ABORT);
                let mut rp: *mut c_void = null_mut();
                let mut rl: c_int = 0;
                let rc = sqlite3changeset_apply_v2(db_t, cs_a.len() as c_int, cs_a.as_mut_ptr().cast(), None, Some(conflict_cb), (&mut ctx as *mut ConflictCtx).cast(), &mut rp, &mut rl, 0);
                let rblob = if rp.is_null() { Vec::new() } else { let v = std::slice::from_raw_parts(rp.cast::<u8>(), rl as usize).to_vec(); sqlite3_free(rp); v };
                let mut reb: *mut sqlite3_rebaser = null_mut();
                assert_eq!(sqlite3rebaser_create(&mut reb), SQLITE_OK);
                assert_eq!(sqlite3rebaser_configure(reb, rblob.len() as c_int, rblob.as_ptr().cast()), SQLITE_OK);
                let mut op: *mut c_void = null_mut();
                let mut ol: c_int = 0;
                assert_eq!(sqlite3rebaser_rebase(reb, cs_b.len() as c_int, cs_b.as_ptr().cast(), &mut ol, &mut op), SQLITE_OK);
                let mut rebased = if op.is_null() { Vec::new() } else { let v = std::slice::from_raw_parts(op.cast::<u8>(), ol as usize).to_vec(); sqlite3_free(op); v };
                sqlite3rebaser_delete(reb);

                let mut it: *mut sqlite3_changeset_iter = null_mut();
                assert_eq!(sqlite3changeset_start(&mut it, rebased.len() as c_int, rebased.as_mut_ptr().cast()), SQLITE_OK);
                let dumped = dump_iter(it);
                parts.push(format!("{label}:rc={rc}:rows={}:iter=[{dumped}]", fmt_rows(query_strs(db_t, "SELECT id,a,b FROM t ORDER BY id"))));
                sqlite3_close(db_a);
                sqlite3_close(db_b);
                sqlite3_close(db_t);
            }
            parts.join(" | ")
        }
        "rebaser_concurrent_delete_vs_update" => {
            let db_a = open_mem();
            let db_b = open_mem();
            let db_t = open_mem();
            let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT); INSERT INTO t VALUES(1,100),(2,200);";
            exec_ok(db_a, schema);
            exec_ok(db_b, schema);
            exec_ok(db_t, schema);
            let mut cs_a = record_cs(db_a, "DELETE FROM t WHERE id=1; UPDATE t SET v=201 WHERE id=2;");
            let cs_b = record_cs(db_b, "UPDATE t SET v=101 WHERE id=1; DELETE FROM t WHERE id=2;");
            exec_ok(db_t, "UPDATE t SET v=101 WHERE id=1; DELETE FROM t WHERE id=2;");

            let mut ctx = ConflictCtx::new(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_REPLACE, SQLITE_CHANGESET_OMIT);
            let mut rp: *mut c_void = null_mut();
            let mut rl: c_int = 0;
            let rc = sqlite3changeset_apply_v2(db_t, cs_a.len() as c_int, cs_a.as_mut_ptr().cast(), None, Some(conflict_cb), (&mut ctx as *mut ConflictCtx).cast(), &mut rp, &mut rl, 0);
            let rblob = if rp.is_null() { Vec::new() } else { let v = std::slice::from_raw_parts(rp.cast::<u8>(), rl as usize).to_vec(); sqlite3_free(rp); v };
            let mut reb: *mut sqlite3_rebaser = null_mut();
            assert_eq!(sqlite3rebaser_create(&mut reb), SQLITE_OK);
            assert_eq!(sqlite3rebaser_configure(reb, rblob.len() as c_int, rblob.as_ptr().cast()), SQLITE_OK);
            let mut op: *mut c_void = null_mut();
            let mut ol: c_int = 0;
            assert_eq!(sqlite3rebaser_rebase(reb, cs_b.len() as c_int, cs_b.as_ptr().cast(), &mut ol, &mut op), SQLITE_OK);
            let mut rebased = if op.is_null() { Vec::new() } else { let v = std::slice::from_raw_parts(op.cast::<u8>(), ol as usize).to_vec(); sqlite3_free(op); v };
            sqlite3rebaser_delete(reb);

            let mut it: *mut sqlite3_changeset_iter = null_mut();
            assert_eq!(sqlite3changeset_start(&mut it, rebased.len() as c_int, rebased.as_mut_ptr().cast()), SQLITE_OK);
            let dumped = dump_iter(it);
            let rows = fmt_rows(query_strs(db_t, "SELECT id, v FROM t ORDER BY id"));
            sqlite3_close(db_a);
            sqlite3_close(db_b);
            sqlite3_close(db_t);
            format!("rc={rc}:c={:?}:rows={rows}:iter=[{dumped}]", ctx.log)
        }
        "rebaser_rebase_strm_tiny_chunks" => {
            let db_a = open_mem();
            let db_b = open_mem();
            let db_t = open_mem();
            let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, x TEXT); INSERT INTO t VALUES(1,'a');";
            exec_ok(db_a, schema);
            exec_ok(db_b, schema);
            exec_ok(db_t, schema);
            let mut cs_a = record_cs(db_a, "UPDATE t SET x='A' WHERE id=1; INSERT INTO t VALUES(2,'A2');");
            let cs_b = record_cs(db_b, "UPDATE t SET x='B' WHERE id=1; INSERT INTO t VALUES(2,'B2');");
            exec_ok(db_t, "UPDATE t SET x='B' WHERE id=1; INSERT INTO t VALUES(2,'B2');");

            let mut ctx = ConflictCtx::new(SQLITE_CHANGESET_REPLACE, SQLITE_CHANGESET_OMIT, SQLITE_CHANGESET_ABORT);
            let mut rp: *mut c_void = null_mut();
            let mut rl: c_int = 0;
            assert_eq!(sqlite3changeset_apply_v2(db_t, cs_a.len() as c_int, cs_a.as_mut_ptr().cast(), None, Some(conflict_cb), (&mut ctx as *mut ConflictCtx).cast(), &mut rp, &mut rl, 0), SQLITE_OK);
            let rblob = std::slice::from_raw_parts(rp.cast::<u8>(), rl as usize).to_vec();
            sqlite3_free(rp);

            let mut reb: *mut sqlite3_rebaser = null_mut();
            assert_eq!(sqlite3rebaser_create(&mut reb), SQLITE_OK);
            assert_eq!(sqlite3rebaser_configure(reb, rblob.len() as c_int, rblob.as_ptr().cast()), SQLITE_OK);

            let mut op: *mut c_void = null_mut();
            let mut ol: c_int = 0;
            assert_eq!(sqlite3rebaser_rebase(reb, cs_b.len() as c_int, cs_b.as_ptr().cast(), &mut ol, &mut op), SQLITE_OK);
            let non_strm = std::slice::from_raw_parts(op.cast::<u8>(), ol as usize).to_vec();
            sqlite3_free(op);

            let mut sin1 = StrmIn { data: &cs_b, pos: 0, chunk: 1, fail_after: None };
            let mut sout1 = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            assert_eq!(sqlite3rebaser_rebase_strm(reb, Some(x_in), (&mut sin1 as *mut StrmIn).cast(), Some(x_out), (&mut sout1 as *mut StrmOut).cast()), SQLITE_OK);

            let mut sin3 = StrmIn { data: &cs_b, pos: 0, chunk: 3, fail_after: None };
            let mut sout3 = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            assert_eq!(sqlite3rebaser_rebase_strm(reb, Some(x_in), (&mut sin3 as *mut StrmIn).cast(), Some(x_out), (&mut sout3 as *mut StrmOut).cast()), SQLITE_OK);

            sqlite3rebaser_delete(reb);
            sqlite3_close(db_a);
            sqlite3_close(db_b);
            sqlite3_close(db_t);
            format!(
                "eq1={} eq3={} len={} hash={:x}",
                non_strm == sout1.buf,
                non_strm == sout3.buf,
                non_strm.len(),
                fnv1a(&non_strm)
            )
        }
        "rebaser_rebase_strm_io_errors" => {
            let db_a = open_mem();
            let db_b = open_mem();
            let db_t = open_mem();
            let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, x TEXT); INSERT INTO t VALUES(1,'a');";
            exec_ok(db_a, schema);
            exec_ok(db_b, schema);
            exec_ok(db_t, schema);
            let mut cs_a = record_cs(db_a, "UPDATE t SET x='A' WHERE id=1;");
            let cs_b = record_cs(db_b, "UPDATE t SET x='B' WHERE id=1;");
            exec_ok(db_t, "UPDATE t SET x='B' WHERE id=1;");
            let mut ctx = ConflictCtx::new(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_OMIT, SQLITE_CHANGESET_ABORT);
            let mut rp: *mut c_void = null_mut();
            let mut rl: c_int = 0;
            assert_eq!(sqlite3changeset_apply_v2(db_t, cs_a.len() as c_int, cs_a.as_mut_ptr().cast(), None, Some(conflict_cb), (&mut ctx as *mut ConflictCtx).cast(), &mut rp, &mut rl, 0), SQLITE_OK);
            let rblob = std::slice::from_raw_parts(rp.cast::<u8>(), rl as usize).to_vec();
            sqlite3_free(rp);

            let mut reb: *mut sqlite3_rebaser = null_mut();
            assert_eq!(sqlite3rebaser_create(&mut reb), SQLITE_OK);
            assert_eq!(sqlite3rebaser_configure(reb, rblob.len() as c_int, rblob.as_ptr().cast()), SQLITE_OK);

            let mut sin_err = StrmIn { data: &cs_b, pos: 0, chunk: 2, fail_after: Some((4, SQLITE_IOERR_READ)) };
            let mut sout_ok = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            let rc_in = sqlite3rebaser_rebase_strm(reb, Some(x_in), (&mut sin_err as *mut StrmIn).cast(), Some(x_out), (&mut sout_ok as *mut StrmOut).cast());

            let mut sin_ok = StrmIn { data: &cs_b, pos: 0, chunk: 2, fail_after: None };
            let mut sout_err = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: Some((1, SQLITE_IOERR_WRITE)) };
            let rc_out = sqlite3rebaser_rebase_strm(reb, Some(x_in), (&mut sin_ok as *mut StrmIn).cast(), Some(x_out), (&mut sout_err as *mut StrmOut).cast());

            sqlite3rebaser_delete(reb);
            sqlite3_close(db_a);
            sqlite3_close(db_b);
            sqlite3_close(db_t);
            format!("rc_in={rc_in} rc_out={rc_out}")
        }
        "rebaser_multiple_rebases_same_instance" => {
            let db_a = open_mem();
            let db_b = open_mem();
            let db_t = open_mem();
            let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT); INSERT INTO t VALUES(1,1),(2,2);";
            exec_ok(db_a, schema);
            exec_ok(db_b, schema);
            exec_ok(db_t, schema);
            let mut cs_a = record_cs(db_a, "UPDATE t SET v=10 WHERE id=1;");
            let cs_b1 = record_cs(db_b, "UPDATE t SET v=20 WHERE id=1;");
            let cs_b2 = record_cs(db_b, "UPDATE t SET v=22 WHERE id=2;");
            exec_ok(db_t, "UPDATE t SET v=20 WHERE id=1;");
            let mut ctx = ConflictCtx::new(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_REPLACE, SQLITE_CHANGESET_ABORT);
            let mut rp: *mut c_void = null_mut();
            let mut rl: c_int = 0;
            assert_eq!(sqlite3changeset_apply_v2(db_t, cs_a.len() as c_int, cs_a.as_mut_ptr().cast(), None, Some(conflict_cb), (&mut ctx as *mut ConflictCtx).cast(), &mut rp, &mut rl, 0), SQLITE_OK);
            let rblob = std::slice::from_raw_parts(rp.cast::<u8>(), rl as usize).to_vec();
            sqlite3_free(rp);

            let mut reb: *mut sqlite3_rebaser = null_mut();
            assert_eq!(sqlite3rebaser_create(&mut reb), SQLITE_OK);
            assert_eq!(sqlite3rebaser_configure(reb, rblob.len() as c_int, rblob.as_ptr().cast()), SQLITE_OK);
            let mut r1 = Vec::new();
            for cs in [&cs_b1, &cs_b2] {
                let mut op: *mut c_void = null_mut();
                let mut ol: c_int = 0;
                assert_eq!(sqlite3rebaser_rebase(reb, cs.len() as c_int, cs.as_ptr().cast(), &mut ol, &mut op), SQLITE_OK);
                let v = if op.is_null() { Vec::new() } else { let b = std::slice::from_raw_parts(op.cast::<u8>(), ol as usize).to_vec(); sqlite3_free(op); b };
                r1.push(format!("{}:{:x}", v.len(), fnv1a(&v)));
            }
            sqlite3rebaser_delete(reb);
            sqlite3_close(db_a);
            sqlite3_close(db_b);
            sqlite3_close(db_t);
            r1.join(",")
        }
        "rebaser_empty_rebase_and_noop" => {
            let db_a = open_mem();
            let db_t = open_mem();
            let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT);";
            exec_ok(db_a, schema);
            exec_ok(db_t, schema);
            let mut cs_a = record_cs(db_a, "INSERT INTO t VALUES(1,1);");
            let mut ctx = ConflictCtx::new(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT);
            let mut rp: *mut c_void = null_mut();
            let mut rl: c_int = -1;
            let rc = sqlite3changeset_apply_v2(db_t, cs_a.len() as c_int, cs_a.as_mut_ptr().cast(), None, Some(conflict_cb), (&mut ctx as *mut ConflictCtx).cast(), &mut rp, &mut rl, 0);
            let none_rebase = rp.is_null() && rl == 0;

            let mut reb: *mut sqlite3_rebaser = null_mut();
            assert_eq!(sqlite3rebaser_create(&mut reb), SQLITE_OK);
            let rc_cfg_empty = sqlite3rebaser_configure(reb, 0, [].as_ptr());
            let mut op: *mut c_void = null_mut();
            let mut ol: c_int = -1;
            let rc_reb_empty = sqlite3rebaser_rebase(reb, 0, [].as_ptr(), &mut ol, &mut op);
            if !op.is_null() {
                sqlite3_free(op);
            }
            sqlite3rebaser_delete(reb);
            sqlite3_close(db_a);
            sqlite3_close(db_t);
            format!("rc={rc} none={none_rebase} cfg0={rc_cfg_empty} reb0={rc_reb_empty} ol={ol}")
        }
        "session_table_filter_selective" => {
            let db = open_mem();
            exec_ok(db, "CREATE TABLE t1(id INTEGER PRIMARY KEY, x); CREATE TABLE t2(id INTEGER PRIMARY KEY, x);");
            let mut sess: *mut sqlite3_session = null_mut();
            assert_eq!(sqlite3session_create(db, c"main".as_ptr(), &mut sess), SQLITE_OK);
            sqlite3session_table_filter(sess, Some(filter_t1_only), null_mut());
            exec_ok(db, "INSERT INTO t1 VALUES(1,'a'); INSERT INTO t2 VALUES(2,'b');");
            let mut n: c_int = 0;
            let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            let mut cs = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
            sqlite3_free(p);
            sqlite3session_delete(sess);
            let mut it: *mut sqlite3_changeset_iter = null_mut();
            assert_eq!(sqlite3changeset_start(&mut it, cs.len() as c_int, cs.as_mut_ptr().cast()), SQLITE_OK);
            let d = dump_iter(it);
            sqlite3_close(db);
            d
        }
        "session_enable_disable_isempty_memory" => {
            let db = open_mem();
            exec_ok(db, "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);");
            let mut sess: *mut sqlite3_session = null_mut();
            assert_eq!(sqlite3session_create(db, c"main".as_ptr(), &mut sess), SQLITE_OK);
            assert_eq!(sqlite3session_attach(sess, null()), SQLITE_OK);
            let e0 = sqlite3session_enable(sess, -1);
            let empty0 = sqlite3session_isempty(sess);
            let e1 = sqlite3session_enable(sess, 0);
            exec_ok(db, "INSERT INTO t VALUES(1,'ignored');");
            let empty1 = sqlite3session_isempty(sess);
            let e2 = sqlite3session_enable(sess, 1);
            exec_ok(db, "INSERT INTO t VALUES(2,'kept');");
            let empty2 = sqlite3session_isempty(sess);
            let mem2 = sqlite3session_memory_used(sess);
            exec_ok(db, "DELETE FROM t WHERE id=2;");
            let empty_after_cancel = sqlite3session_isempty(sess);
            let mut n: c_int = 0;
            let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            if !p.is_null() { sqlite3_free(p); }
            sqlite3session_delete(sess);
            sqlite3_close(db);
            format!("en={e0},{e1},{e2} empty={empty0},{empty1},{empty2},{empty_after_cancel} mem_pos={} cs_len={n}", mem2 > 0)
        }
        "session_indirect_and_triggers" => {
            let db = open_mem();
            exec_ok(db, "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT); CREATE TABLE log(id INTEGER PRIMARY KEY, v INT);
                CREATE TRIGGER tr AFTER INSERT ON t BEGIN INSERT INTO log VALUES(new.id+100, new.v); END;");
            let mut sess: *mut sqlite3_session = null_mut();
            assert_eq!(sqlite3session_create(db, c"main".as_ptr(), &mut sess), SQLITE_OK);
            assert_eq!(sqlite3session_attach(sess, null()), SQLITE_OK);
            let i0 = sqlite3session_indirect(sess, -1);
            exec_ok(db, "INSERT INTO t VALUES(1,10);");
            let i1 = sqlite3session_indirect(sess, 1);
            exec_ok(db, "INSERT INTO t VALUES(2,20);");
            let i2 = sqlite3session_indirect(sess, 0);
            let mut n: c_int = 0;
            let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            let mut cs = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
            sqlite3_free(p);
            sqlite3session_delete(sess);
            let mut it: *mut sqlite3_changeset_iter = null_mut();
            assert_eq!(sqlite3changeset_start(&mut it, cs.len() as c_int, cs.as_mut_ptr().cast()), SQLITE_OK);
            let d = dump_iter(it);
            sqlite3_close(db);
            format!("ind={i0},{i1},{i2} {d}")
        }
        "session_object_config_size_and_rowid" => {
            let db = open_mem();
            exec_ok(db, "CREATE TABLE nopk(a INT, b TEXT); INSERT INTO nopk VALUES(1,'init');");
            let mut sess: *mut sqlite3_session = null_mut();
            assert_eq!(sqlite3session_create(db, c"main".as_ptr(), &mut sess), SQLITE_OK);
            let mut one: c_int = 1;
            let rc_sz = sqlite3session_object_config(sess, SQLITE_SESSION_OBJCONFIG_SIZE, (&mut one as *mut c_int).cast());
            let mut one2: c_int = 1;
            let rc_rw = sqlite3session_object_config(sess, SQLITE_SESSION_OBJCONFIG_ROWID, (&mut one2 as *mut c_int).cast());
            assert_eq!(sqlite3session_attach(sess, null()), SQLITE_OK);
            let sz0 = sqlite3session_changeset_size(sess);
            exec_ok(db, "INSERT INTO nopk VALUES(2,'added'); UPDATE nopk SET b='upd' WHERE a=1;");
            let sz1 = sqlite3session_changeset_size(sess);
            let mut n: c_int = 0;
            let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            let mut cs = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
            sqlite3_free(p);
            sqlite3session_delete(sess);

            let db2 = open_mem();
            exec_ok(db2, "CREATE TABLE nopk(a INT, b TEXT); INSERT INTO nopk VALUES(1,'init');");
            let mut ctx = ConflictCtx::new(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT);
            let rc_app = sqlite3changeset_apply(db2, cs.len() as c_int, cs.as_mut_ptr().cast(), None, Some(conflict_cb), (&mut ctx as *mut ConflictCtx).cast());
            let rows2 = fmt_rows(query_strs(db2, "SELECT rowid, a, b FROM nopk ORDER BY rowid"));
            sqlite3_close(db);
            sqlite3_close(db2);
            format!("rc={rc_sz},{rc_rw},{rc_app} sz0={sz0} bound_ok={} rows={rows2}", sz1 >= n as i64)
        }
        "session_diff_tables_and_errors" => {
            let db = open_mem();
            exec_ok(db, "ATTACH ':memory:' AS fromdb;
                CREATE TABLE main.t(id INTEGER PRIMARY KEY, v TEXT);
                CREATE TABLE fromdb.t(id INTEGER PRIMARY KEY, v TEXT);
                INSERT INTO main.t VALUES(1,'same'),(2,'updated'),(4,'inserted');
                INSERT INTO fromdb.t VALUES(1,'same'),(2,'old'),(3,'deleted');
                CREATE TABLE main.bad(id INTEGER PRIMARY KEY, a INT);
                CREATE TABLE fromdb.bad(id INTEGER PRIMARY KEY, a INT, b INT);");
            let mut sess: *mut sqlite3_session = null_mut();
            assert_eq!(sqlite3session_create(db, c"main".as_ptr(), &mut sess), SQLITE_OK);
            let mut err: *mut c_char = null_mut();
            let rc_ok = sqlite3session_diff(sess, c"fromdb".as_ptr(), c"t".as_ptr(), &mut err);
            if !err.is_null() { sqlite3_free(err.cast()); err = null_mut(); }
            let rc_noop = sqlite3session_diff(sess, c"fromdb".as_ptr(), c"missing_tbl".as_ptr(), &mut err);
            if !err.is_null() { sqlite3_free(err.cast()); err = null_mut(); }
            let rc_bad = sqlite3session_diff(sess, c"fromdb".as_ptr(), c"bad".as_ptr(), &mut err);
            let msg_bad = cstr_opt(err);
            if !err.is_null() { sqlite3_free(err.cast()); err = null_mut(); }
            let rc_nodb = sqlite3session_diff(sess, c"nosuchdb".as_ptr(), c"t".as_ptr(), &mut err);
            if !err.is_null() { sqlite3_free(err.cast()); }

            let mut n: c_int = 0;
            let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            let mut cs = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
            sqlite3_free(p);
            sqlite3session_delete(sess);

            let db_from = open_mem();
            exec_ok(db_from, "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT); INSERT INTO t VALUES(1,'same'),(2,'old'),(3,'deleted');");
            let mut ctx = ConflictCtx::new(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT);
            assert_eq!(sqlite3changeset_apply(db_from, cs.len() as c_int, cs.as_mut_ptr().cast(), None, Some(conflict_cb), (&mut ctx as *mut ConflictCtx).cast()), SQLITE_OK);
            let rows_m = fmt_rows(query_strs(db, "SELECT id, v FROM main.t ORDER BY id"));
            let rows_f = fmt_rows(query_strs(db_from, "SELECT id, v FROM t ORDER BY id"));
            sqlite3_close(db);
            sqlite3_close(db_from);
            format!("rc={rc_ok},{rc_noop},{rc_bad}({:?}),{rc_nodb} eq={}", msg_bad, rows_m == rows_f)
        }
        "changeset_iter_op_pk_old_new_conflict" => {
            let db_a = open_mem();
            let db_b = open_mem();
            let schema = "CREATE TABLE t(a INT, b TEXT, c REAL, PRIMARY KEY(b, a)) WITHOUT ROWID; INSERT INTO t VALUES(1,'k1',1.5),(2,'k2',2.5);";
            exec_ok(db_a, schema);
            exec_ok(db_b, schema);
            let mut cs = record_cs(db_a, "INSERT INTO t VALUES(3,'k3',3.5); UPDATE t SET c=9.5 WHERE b='k1'; DELETE FROM t WHERE b='k2';");
            let mut it: *mut sqlite3_changeset_iter = null_mut();
            assert_eq!(sqlite3changeset_start(&mut it, cs.len() as c_int, cs.as_mut_ptr().cast()), SQLITE_OK);
            let dumped = dump_iter(it);

            exec_ok(db_b, "INSERT INTO t VALUES(3,'k3',99.0); UPDATE t SET c=88.0 WHERE b='k1';");
            let mut ctx = ConflictCtx::new(SQLITE_CHANGESET_OMIT, SQLITE_CHANGESET_OMIT, SQLITE_CHANGESET_OMIT);
            ctx.capture_conflict_vals = true;
            let rc = sqlite3changeset_apply(db_b, cs.len() as c_int, cs.as_mut_ptr().cast(), None, Some(conflict_cb), (&mut ctx as *mut ConflictCtx).cast());
            sqlite3_close(db_a);
            sqlite3_close(db_b);
            format!("rc={rc} c={:?} iter=[{dumped}]", ctx.log)
        }
        "changeset_fk_conflicts_and_flags" => {
            let db_a = open_mem();
            let db_b = open_mem();
            let schema = "PRAGMA foreign_keys=ON;
                CREATE TABLE p(id INTEGER PRIMARY KEY);
                CREATE TABLE c(id INTEGER PRIMARY KEY, pid INT REFERENCES p(id));
                INSERT INTO p VALUES(1),(2); INSERT INTO c VALUES(10,1);";
            exec_ok(db_a, schema);
            exec_ok(db_b, schema);
            let mut cs = record_cs(db_a, "DELETE FROM c WHERE id=10; DELETE FROM p WHERE id=1;");
            // On db_b, an extra child row references p(1), so deleting p(1) triggers FK conflict
            exec_ok(db_b, "INSERT INTO c VALUES(11,1);");
            let mut ctx = ConflictCtx::new(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT);
            ctx.capture_fk = true;
            let rc = sqlite3changeset_apply_v2(
                db_b,
                cs.len() as c_int,
                cs.as_mut_ptr().cast(),
                None,
                Some(conflict_cb),
                (&mut ctx as *mut ConflictCtx).cast(),
                null_mut(),
                null_mut(),
                SQLITE_CHANGESETAPPLY_NOSAVEPOINT,
            );
            // Also test INVERT flag on a clean DB
            let db_c = open_mem();
            exec_ok(db_c, "PRAGMA foreign_keys=ON; CREATE TABLE p(id INTEGER PRIMARY KEY); CREATE TABLE c(id INTEGER PRIMARY KEY, pid INT REFERENCES p(id)); INSERT INTO p VALUES(2);");
            let mut ctx_inv = ConflictCtx::new(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT);
            let rc_inv = sqlite3changeset_apply_v2(
                db_c,
                cs.len() as c_int,
                cs.as_mut_ptr().cast(),
                None,
                Some(conflict_cb),
                (&mut ctx_inv as *mut ConflictCtx).cast(),
                null_mut(),
                null_mut(),
                SQLITE_CHANGESETAPPLY_INVERT | SQLITE_CHANGESETAPPLY_IGNORENOOP,
            );
            let rows_c = fmt_rows(query_strs(db_c, "SELECT id, pid FROM c ORDER BY id"));
            sqlite3_close(db_a);
            sqlite3_close(db_b);
            sqlite3_close(db_c);
            format!("rc={rc} c={:?} rc_inv={rc_inv} rows_c={rows_c}", ctx.log)
        }
        "changeset_apply_v3_per_change_filter" => {
            unsafe extern "C" fn filter_even_id(_ctx: *mut c_void, it: *mut sqlite3_changeset_iter) -> c_int {
                let mut v: *mut sqlite3_value = null_mut();
                if sqlite3changeset_new(it, 0, &mut v) == SQLITE_OK && !v.is_null() {
                    return i32::from(sqlite3_value_int64(v) % 2 == 0);
                }
                1
            }
            let db_a = open_mem();
            let db_b = open_mem();
            let schema = "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);";
            exec_ok(db_a, schema);
            exec_ok(db_b, schema);
            let mut cs = record_cs(db_a, "INSERT INTO t VALUES(1,'a'),(2,'b'),(3,'c'),(4,'d');");
            let mut ctx = ConflictCtx::new(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT);
            let rc = sqlite3changeset_apply_v3(
                db_b,
                cs.len() as c_int,
                cs.as_mut_ptr().cast(),
                Some(filter_even_id),
                Some(conflict_cb),
                (&mut ctx as *mut ConflictCtx).cast(),
                null_mut(),
                null_mut(),
                0,
            );
            let rows = fmt_rows(query_strs(db_b, "SELECT id, v FROM t ORDER BY id"));
            sqlite3_close(db_a);
            sqlite3_close(db_b);
            format!("rc={rc} rows={rows}")
        }
        "changeset_start_v2_invert_flag" => {
            let db_a = open_mem();
            exec_ok(db_a, "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT); INSERT INTO t VALUES(1,'old');");
            let mut cs = record_cs(db_a, "INSERT INTO t VALUES(2,'ins'); UPDATE t SET v='new' WHERE id=1;");
            let mut it1: *mut sqlite3_changeset_iter = null_mut();
            assert_eq!(sqlite3changeset_start_v2(&mut it1, cs.len() as c_int, cs.as_mut_ptr().cast(), SQLITE_CHANGESETSTART_INVERT), SQLITE_OK);
            let d1 = dump_iter(it1);

            let mut inv_p: *mut c_void = null_mut();
            let mut inv_n: c_int = 0;
            assert_eq!(sqlite3changeset_invert(cs.len() as c_int, cs.as_ptr().cast(), &mut inv_n, &mut inv_p), SQLITE_OK);
            let mut inv = std::slice::from_raw_parts(inv_p.cast::<u8>(), inv_n as usize).to_vec();
            sqlite3_free(inv_p);
            let mut it2: *mut sqlite3_changeset_iter = null_mut();
            assert_eq!(sqlite3changeset_start(&mut it2, inv.len() as c_int, inv.as_mut_ptr().cast()), SQLITE_OK);
            let d2 = dump_iter(it2);
            sqlite3_close(db_a);
            format!("eq={} d1=[{d1}]", d1 == d2)
        }
        "changegroup_schema_and_add_change" => {
            let db1 = open_mem();
            let db2 = open_mem();
            exec_ok(db1, "CREATE TABLE t(id INTEGER PRIMARY KEY, a INT);");
            exec_ok(db2, "CREATE TABLE t(id INTEGER PRIMARY KEY, a INT, b TEXT DEFAULT 'def');");
            let mut cs1 = record_cs(db1, "INSERT INTO t VALUES(1,10);");
            let mut cs2 = record_cs(db2, "INSERT INTO t VALUES(2,20,'custom'); UPDATE t SET b='u' WHERE id=1;");
            let mut cg: *mut sqlite3_changegroup = null_mut();
            assert_eq!(sqlite3changegroup_new(&mut cg), SQLITE_OK);
            assert_eq!(sqlite3changegroup_schema(cg, db2, c"main".as_ptr()), SQLITE_OK);
            assert_eq!(sqlite3changegroup_add(cg, cs1.len() as c_int, cs1.as_mut_ptr().cast()), SQLITE_OK);
            // Add only the INSERT from cs2 via add_change
            let mut it: *mut sqlite3_changeset_iter = null_mut();
            assert_eq!(sqlite3changeset_start(&mut it, cs2.len() as c_int, cs2.as_mut_ptr().cast()), SQLITE_OK);
            let mut added = 0;
            while sqlite3changeset_next(it) == SQLITE_ROW {
                let mut tab: *const c_char = null();
                let mut nc: c_int = 0;
                let mut op: c_int = 0;
                assert_eq!(sqlite3changeset_op(it, &mut tab, &mut nc, &mut op, null_mut()), SQLITE_OK);
                if op == SQLITE_INSERT {
                    assert_eq!(sqlite3changegroup_add_change(cg, it), SQLITE_OK);
                    added += 1;
                }
            }
            assert_eq!(sqlite3changeset_finalize(it), SQLITE_OK);
            let mut out_p: *mut c_void = null_mut();
            let mut out_n: c_int = 0;
            assert_eq!(sqlite3changegroup_output(cg, &mut out_n, &mut out_p), SQLITE_OK);
            let mut combined = std::slice::from_raw_parts(out_p.cast::<u8>(), out_n as usize).to_vec();
            sqlite3_free(out_p);
            sqlite3changegroup_delete(cg);

            let db_target = open_mem();
            exec_ok(db_target, "CREATE TABLE t(id INTEGER PRIMARY KEY, a INT, b TEXT DEFAULT 'def');");
            let mut ctx = ConflictCtx::new(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT);
            assert_eq!(sqlite3changeset_apply(db_target, combined.len() as c_int, combined.as_mut_ptr().cast(), None, Some(conflict_cb), (&mut ctx as *mut ConflictCtx).cast()), SQLITE_OK);
            let rows = fmt_rows(query_strs(db_target, "SELECT id, a, b FROM t ORDER BY id"));
            sqlite3_close(db1);
            sqlite3_close(db2);
            sqlite3_close(db_target);
            format!("added={added} rows={rows}")
        }
        "changegroup_manual_change_builders_and_config" => {
            let db = open_mem();
            exec_ok(db, "CREATE TABLE t(id INTEGER PRIMARY KEY, i INT, r REAL, s TEXT, b BLOB, n INT);");
            let mut cg: *mut sqlite3_changegroup = null_mut();
            assert_eq!(sqlite3changegroup_new(&mut cg), SQLITE_OK);
            let mut ps_flag: c_int = 1;
            let rc_cfg = sqlite3changegroup_config(cg, SQLITE_CHANGEGROUP_CONFIG_PATCHSET, (&mut ps_flag as *mut c_int).cast());
            let mut err: *mut c_char = null_mut();
            let rc_no_schema = sqlite3changegroup_change_begin(cg, SQLITE_INSERT, c"t".as_ptr(), 0, &mut err);
            let msg_no_schema = cstr_opt(err);
            if !err.is_null() { sqlite3_free(err.cast()); err = null_mut(); }

            assert_eq!(sqlite3changegroup_schema(cg, db, c"main".as_ptr()), SQLITE_OK);
            // Discarded change
            assert_eq!(sqlite3changegroup_change_begin(cg, SQLITE_INSERT, c"t".as_ptr(), 0, &mut err), SQLITE_OK);
            assert_eq!(sqlite3changegroup_change_int64(cg, 1, 0, 99), SQLITE_OK);
            assert_eq!(sqlite3changegroup_change_finish(cg, 1, &mut err), SQLITE_OK);

            // Real INSERT change
            assert_eq!(sqlite3changegroup_change_begin(cg, SQLITE_INSERT, c"t".as_ptr(), 1, &mut err), SQLITE_OK);
            assert_eq!(sqlite3changegroup_change_int64(cg, 1, 0, 1), SQLITE_OK);
            assert_eq!(sqlite3changegroup_change_int64(cg, 1, 1, 42), SQLITE_OK);
            assert_eq!(sqlite3changegroup_change_double(cg, 1, 2, 3.25), SQLITE_OK);
            assert_eq!(sqlite3changegroup_change_text(cg, 1, 3, c"hello".as_ptr(), 5), SQLITE_OK);
            let blob = [0xdeu8, 0xad, 0xbe, 0xef];
            assert_eq!(sqlite3changegroup_change_blob(cg, 1, 4, blob.as_ptr().cast(), blob.len() as c_int), SQLITE_OK);
            assert_eq!(sqlite3changegroup_change_null(cg, 1, 5), SQLITE_OK);
            assert_eq!(sqlite3changegroup_change_finish(cg, 0, &mut err), SQLITE_OK);

            let mut out_p: *mut c_void = null_mut();
            let mut out_n: c_int = 0;
            assert_eq!(sqlite3changegroup_output(cg, &mut out_n, &mut out_p), SQLITE_OK);
            let mut cs = std::slice::from_raw_parts(out_p.cast::<u8>(), out_n as usize).to_vec();
            sqlite3_free(out_p);
            sqlite3changegroup_delete(cg);

            let mut ctx = ConflictCtx::new(SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT, SQLITE_CHANGESET_ABORT);
            assert_eq!(sqlite3changeset_apply(db, cs.len() as c_int, cs.as_mut_ptr().cast(), None, Some(conflict_cb), (&mut ctx as *mut ConflictCtx).cast()), SQLITE_OK);
            let rows = fmt_rows(query_strs(db, "SELECT id, i, r, s, b, n FROM t"));
            sqlite3_close(db);
            format!("rc_cfg={rc_cfg}:{ps_flag} rc_no_schema={rc_no_schema}({msg_no_schema:?}) rows={rows}")
        }
        _ => return None,
    };
    Some(out)
}
