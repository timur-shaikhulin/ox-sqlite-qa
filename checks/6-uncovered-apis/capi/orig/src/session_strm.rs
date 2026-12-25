use crate::c_ext::*;
use crate::util::*;
use libsqlite3_sys::*;
use std::ffi::{c_char, c_int, c_void};
use std::path::Path;
use std::ptr::{null, null_mut};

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

unsafe extern "C" fn omit_conflict(_ctx: *mut c_void, _e: c_int, _it: *mut sqlite3_changeset_iter) -> c_int {
    SQLITE_CHANGESET_OMIT
}

unsafe extern "C" fn replace_conflict(_ctx: *mut c_void, e: c_int, _it: *mut sqlite3_changeset_iter) -> c_int {
    match e {
        SQLITE_CHANGESET_DATA | SQLITE_CHANGESET_CONFLICT => SQLITE_CHANGESET_REPLACE,
        _ => SQLITE_CHANGESET_OMIT,
    }
}

unsafe fn make_sample_db_and_sess() -> (*mut sqlite3, *mut sqlite3_session) {
    let db = open_mem();
    exec_ok(db, "CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT, b BLOB, c REAL); INSERT INTO t VALUES(1,'init',x'0102',1.25),(2,'del',x'ff',2.5);");
    let mut sess: *mut sqlite3_session = null_mut();
    assert_eq!(sqlite3session_create(db, c"main".as_ptr(), &mut sess), SQLITE_OK);
    assert_eq!(sqlite3session_attach(sess, null()), SQLITE_OK);
    exec_ok(db, "INSERT INTO t VALUES(3,'new',x'aabbcc',3.75); UPDATE t SET a='changed' WHERE id=1; DELETE FROM t WHERE id=2;");
    (db, sess)
}

unsafe fn dump_iter(it: *mut sqlite3_changeset_iter) -> String {
    let mut items = Vec::new();
    loop {
        let s = sqlite3changeset_next(it);
        if s == SQLITE_DONE {
            break;
        }
        if s != SQLITE_ROW {
            items.push(format!("err={s}"));
            break;
        }
        let mut tab: *const c_char = null();
        let mut nc: c_int = 0;
        let mut op: c_int = 0;
        let mut ind: c_int = 0;
        assert_eq!(sqlite3changeset_op(it, &mut tab, &mut nc, &mut op, &mut ind), SQLITE_OK);
        items.push(format!("{}:{op}:{nc}:{ind}", cstr_opt(tab).unwrap_or_default()));
    }
    items.sort();
    let fin = sqlite3changeset_finalize(it);
    format!("fin={fin}:{}", items.join(","))
}

pub fn run(case: &str, _dir: &Path) -> Option<String> {
    unsafe { run_inner(case) }
}

unsafe fn run_inner(case: &str) -> Option<String> {
    let out = match case {
        "strm_session_changeset_and_patchset" => {
            let mut strmsz: c_int = 17;
            let rc_cfg = sqlite3session_config(SQLITE_SESSION_CONFIG_STRMSIZE, (&mut strmsz as *mut c_int).cast());
            let (db, sess) = make_sample_db_and_sess();

            let mut n1: c_int = 0;
            let mut p1: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n1, &mut p1), SQLITE_OK);
            let cs = std::slice::from_raw_parts(p1.cast::<u8>(), n1 as usize).to_vec();
            sqlite3_free(p1);

            let mut sout_cs = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            assert_eq!(sqlite3session_changeset_strm(sess, Some(x_out), (&mut sout_cs as *mut StrmOut).cast()), SQLITE_OK);

            let mut n2: c_int = 0;
            let mut p2: *mut c_void = null_mut();
            assert_eq!(sqlite3session_patchset(sess, &mut n2, &mut p2), SQLITE_OK);
            let ps = std::slice::from_raw_parts(p2.cast::<u8>(), n2 as usize).to_vec();
            sqlite3_free(p2);

            let mut sout_ps = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            assert_eq!(sqlite3session_patchset_strm(sess, Some(x_out), (&mut sout_ps as *mut StrmOut).cast()), SQLITE_OK);

            let mut restore: c_int = 1024;
            let _ = sqlite3session_config(SQLITE_SESSION_CONFIG_STRMSIZE, (&mut restore as *mut c_int).cast());

            sqlite3session_delete(sess);
            sqlite3_close(db);
            format!(
                "cfg={rc_cfg}:{strmsz} cs_eq={} ps_eq={} cs_calls={} ps_calls={} hashes={:x},{:x}",
                cs == sout_cs.buf,
                ps == sout_ps.buf,
                sout_cs.calls > 1,
                sout_ps.calls > 1,
                fnv1a(&cs),
                fnv1a(&ps)
            )
        }
        "strm_session_output_error" => {
            let mut strmsz: c_int = 8;
            let _ = sqlite3session_config(SQLITE_SESSION_CONFIG_STRMSIZE, (&mut strmsz as *mut c_int).cast());
            let (db, sess) = make_sample_db_and_sess();
            let mut sout1 = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: Some((1, SQLITE_IOERR_WRITE)) };
            let rc1 = sqlite3session_changeset_strm(sess, Some(x_out), (&mut sout1 as *mut StrmOut).cast());
            let mut sout2 = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: Some((2, SQLITE_ABORT)) };
            let rc2 = sqlite3session_patchset_strm(sess, Some(x_out), (&mut sout2 as *mut StrmOut).cast());
            let mut restore: c_int = 1024;
            let _ = sqlite3session_config(SQLITE_SESSION_CONFIG_STRMSIZE, (&mut restore as *mut c_int).cast());
            sqlite3session_delete(sess);
            sqlite3_close(db);
            format!("rc1={rc1} rc2={rc2}")
        }
        "strm_changeset_invert_1byte_3byte_7byte" => {
            let (db, sess) = make_sample_db_and_sess();
            let mut n: c_int = 0;
            let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            let cs = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
            sqlite3_free(p);
            sqlite3session_delete(sess);
            sqlite3_close(db);

            let mut inv_p: *mut c_void = null_mut();
            let mut inv_n: c_int = 0;
            assert_eq!(sqlite3changeset_invert(cs.len() as c_int, cs.as_ptr().cast(), &mut inv_n, &mut inv_p), SQLITE_OK);
            let inv = std::slice::from_raw_parts(inv_p.cast::<u8>(), inv_n as usize).to_vec();
            sqlite3_free(inv_p);

            let mut eqs = Vec::new();
            for chunk in [1usize, 3, 7] {
                let mut sin = StrmIn { data: &cs, pos: 0, chunk, fail_after: None };
                let mut sout = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
                assert_eq!(sqlite3changeset_invert_strm(Some(x_in), (&mut sin as *mut StrmIn).cast(), Some(x_out), (&mut sout as *mut StrmOut).cast()), SQLITE_OK);
                eqs.push(format!("{chunk}:{}", inv == sout.buf));
            }
            format!("{} hash={:x}", eqs.join(","), fnv1a(&inv))
        }
        "strm_changeset_invert_empty_and_errors" => {
            let (db, sess) = make_sample_db_and_sess();
            let mut n: c_int = 0;
            let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            let cs = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
            sqlite3_free(p);
            sqlite3session_delete(sess);
            sqlite3_close(db);

            let empty: [u8; 0] = [];
            let mut sin0 = StrmIn { data: &empty, pos: 0, chunk: 1, fail_after: None };
            let mut sout0 = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            let rc0 = sqlite3changeset_invert_strm(Some(x_in), (&mut sin0 as *mut StrmIn).cast(), Some(x_out), (&mut sout0 as *mut StrmOut).cast());

            let mut sin_err = StrmIn { data: &cs, pos: 0, chunk: 2, fail_after: Some((5, SQLITE_IOERR_READ)) };
            let mut sout_ok = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            let rc_in = sqlite3changeset_invert_strm(Some(x_in), (&mut sin_err as *mut StrmIn).cast(), Some(x_out), (&mut sout_ok as *mut StrmOut).cast());

            let mut sin_ok = StrmIn { data: &cs, pos: 0, chunk: 4, fail_after: None };
            let mut sout_err = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: Some((1, SQLITE_IOERR_WRITE)) };
            let rc_out = sqlite3changeset_invert_strm(Some(x_in), (&mut sin_ok as *mut StrmIn).cast(), Some(x_out), (&mut sout_err as *mut StrmOut).cast());
            format!("rc0={rc0}:{} rc_in={rc_in} rc_out={rc_out}", sout0.buf.len())
        }
        "strm_changeset_concat_chunks_and_errors" => {
            let db = open_mem();
            exec_ok(db, "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);");
            let mut s1: *mut sqlite3_session = null_mut();
            assert_eq!(sqlite3session_create(db, c"main".as_ptr(), &mut s1), SQLITE_OK);
            assert_eq!(sqlite3session_attach(s1, null()), SQLITE_OK);
            exec_ok(db, "INSERT INTO t VALUES(1,'a'),(2,'b');");
            let mut n1: c_int = 0; let mut p1: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(s1, &mut n1, &mut p1), SQLITE_OK);
            let mut cs1 = std::slice::from_raw_parts(p1.cast::<u8>(), n1 as usize).to_vec();
            sqlite3_free(p1); sqlite3session_delete(s1);

            let mut s2: *mut sqlite3_session = null_mut();
            assert_eq!(sqlite3session_create(db, c"main".as_ptr(), &mut s2), SQLITE_OK);
            assert_eq!(sqlite3session_attach(s2, null()), SQLITE_OK);
            exec_ok(db, "UPDATE t SET v='aa' WHERE id=1; DELETE FROM t WHERE id=2; INSERT INTO t VALUES(3,'c');");
            let mut n2: c_int = 0; let mut p2: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(s2, &mut n2, &mut p2), SQLITE_OK);
            let mut cs2 = std::slice::from_raw_parts(p2.cast::<u8>(), n2 as usize).to_vec();
            sqlite3_free(p2); sqlite3session_delete(s2);
            sqlite3_close(db);

            let mut nout: c_int = 0; let mut pout: *mut c_void = null_mut();
            assert_eq!(sqlite3changeset_concat(cs1.len() as c_int, cs1.as_mut_ptr().cast(), cs2.len() as c_int, cs2.as_mut_ptr().cast(), &mut nout, &mut pout), SQLITE_OK);
            let non_strm = std::slice::from_raw_parts(pout.cast::<u8>(), nout as usize).to_vec();
            sqlite3_free(pout);

            let mut sa = StrmIn { data: &cs1, pos: 0, chunk: 1, fail_after: None };
            let mut sb = StrmIn { data: &cs2, pos: 0, chunk: 3, fail_after: None };
            let mut sout = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            let rc_ok = sqlite3changeset_concat_strm(Some(x_in), (&mut sa as *mut StrmIn).cast(), Some(x_in), (&mut sb as *mut StrmIn).cast(), Some(x_out), (&mut sout as *mut StrmOut).cast());

            let mut sa_e = StrmIn { data: &cs1, pos: 0, chunk: 1, fail_after: Some((3, SQLITE_IOERR_READ)) };
            let mut sb_ok = StrmIn { data: &cs2, pos: 0, chunk: 3, fail_after: None };
            let mut sout_ok = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            let rc_ea = sqlite3changeset_concat_strm(Some(x_in), (&mut sa_e as *mut StrmIn).cast(), Some(x_in), (&mut sb_ok as *mut StrmIn).cast(), Some(x_out), (&mut sout_ok as *mut StrmOut).cast());

            let mut sa_ok = StrmIn { data: &cs1, pos: 0, chunk: 5, fail_after: None };
            let mut sb_e = StrmIn { data: &cs2, pos: 0, chunk: 2, fail_after: Some((3, SQLITE_ABORT)) };
            let mut sout_ok2 = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            let rc_eb = sqlite3changeset_concat_strm(Some(x_in), (&mut sa_ok as *mut StrmIn).cast(), Some(x_in), (&mut sb_e as *mut StrmIn).cast(), Some(x_out), (&mut sout_ok2 as *mut StrmOut).cast());

            format!("rc={rc_ok},{rc_ea},{rc_eb} eq={} hash={:x}", non_strm == sout.buf, fnv1a(&non_strm))
        }
        "strm_changeset_start_1byte_chunks" => {
            let (db, sess) = make_sample_db_and_sess();
            let mut n: c_int = 0; let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            let mut cs = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
            sqlite3_free(p); sqlite3session_delete(sess); sqlite3_close(db);

            let mut it1: *mut sqlite3_changeset_iter = null_mut();
            assert_eq!(sqlite3changeset_start(&mut it1, cs.len() as c_int, cs.as_mut_ptr().cast()), SQLITE_OK);
            let d1 = dump_iter(it1);

            let mut sin = StrmIn { data: &cs, pos: 0, chunk: 1, fail_after: None };
            let mut it2: *mut sqlite3_changeset_iter = null_mut();
            assert_eq!(sqlite3changeset_start_strm(&mut it2, Some(x_in), (&mut sin as *mut StrmIn).cast()), SQLITE_OK);
            let d2 = dump_iter(it2);
            format!("eq={} {d2}", d1 == d2)
        }
        "strm_changeset_start_v2_invert_chunks" => {
            let (db, sess) = make_sample_db_and_sess();
            let mut n: c_int = 0; let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            let mut cs = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
            sqlite3_free(p); sqlite3session_delete(sess); sqlite3_close(db);

            let mut it1: *mut sqlite3_changeset_iter = null_mut();
            assert_eq!(sqlite3changeset_start_v2(&mut it1, cs.len() as c_int, cs.as_mut_ptr().cast(), SQLITE_CHANGESETSTART_INVERT), SQLITE_OK);
            let d1 = dump_iter(it1);

            let mut sin = StrmIn { data: &cs, pos: 0, chunk: 2, fail_after: None };
            let mut it2: *mut sqlite3_changeset_iter = null_mut();
            assert_eq!(sqlite3changeset_start_v2_strm(&mut it2, Some(x_in), (&mut sin as *mut StrmIn).cast(), SQLITE_CHANGESETSTART_INVERT), SQLITE_OK);
            let d2 = dump_iter(it2);
            format!("eq={} {d2}", d1 == d2)
        }
        "strm_changeset_start_midstream_error" => {
            let (db, sess) = make_sample_db_and_sess();
            let mut n: c_int = 0; let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            let cs = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
            sqlite3_free(p); sqlite3session_delete(sess); sqlite3_close(db);

            let mut sin = StrmIn { data: &cs, pos: 0, chunk: 2, fail_after: Some((6, SQLITE_IOERR_READ)) };
            let mut it: *mut sqlite3_changeset_iter = null_mut();
            let rc_start = sqlite3changeset_start_strm(&mut it, Some(x_in), (&mut sin as *mut StrmIn).cast());
            let rc_fin = if rc_start == SQLITE_OK && !it.is_null() {
                let mut steps = 0;
                let mut last_s = SQLITE_OK;
                loop {
                    let s = sqlite3changeset_next(it);
                    if s != SQLITE_ROW { last_s = s; break; }
                    steps += 1;
                }
                let fin = sqlite3changeset_finalize(it);
                format!("steps={steps}:last={last_s}:fin={fin}")
            } else {
                format!("start_err={rc_start}")
            };
            rc_fin
        }
        "strm_changeset_apply_1byte_chunks" => {
            let (db, sess) = make_sample_db_and_sess();
            let mut n: c_int = 0; let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            let mut cs = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
            sqlite3_free(p); sqlite3session_delete(sess); sqlite3_close(db);

            let init = "CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT, b BLOB, c REAL); INSERT INTO t VALUES(1,'init',x'0102',1.25),(2,'del',x'ff',2.5);";
            let db1 = open_mem(); exec_ok(db1, init);
            let db2 = open_mem(); exec_ok(db2, init);

            assert_eq!(sqlite3changeset_apply(db1, cs.len() as c_int, cs.as_mut_ptr().cast(), None, Some(omit_conflict), null_mut()), SQLITE_OK);
            let mut sin = StrmIn { data: &cs, pos: 0, chunk: 1, fail_after: None };
            assert_eq!(sqlite3changeset_apply_strm(db2, Some(x_in), (&mut sin as *mut StrmIn).cast(), None, Some(omit_conflict), null_mut()), SQLITE_OK);

            let r1 = fmt_rows(query_strs(db1, "SELECT id, a, b, c FROM t ORDER BY id"));
            let r2 = fmt_rows(query_strs(db2, "SELECT id, a, b, c FROM t ORDER BY id"));
            sqlite3_close(db1); sqlite3_close(db2);
            format!("eq={} rows={r2}", r1 == r2)
        }
        "strm_changeset_apply_v2_and_v3_chunks" => {
            unsafe extern "C" fn keep_all(_ctx: *mut c_void, _it: *mut sqlite3_changeset_iter) -> c_int { 1 }
            let (db, sess) = make_sample_db_and_sess();
            let mut n: c_int = 0; let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            let cs = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
            sqlite3_free(p); sqlite3session_delete(sess); sqlite3_close(db);

            let init = "CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT, b BLOB, c REAL); INSERT INTO t VALUES(1,'other',x'0102',1.25),(2,'del',x'ff',2.5);";
            let db2 = open_mem(); exec_ok(db2, init);
            let db3 = open_mem(); exec_ok(db3, init);

            let mut sin2 = StrmIn { data: &cs, pos: 0, chunk: 3, fail_after: None };
            let mut rp2: *mut c_void = null_mut(); let mut rl2: c_int = 0;
            assert_eq!(sqlite3changeset_apply_v2_strm(db2, Some(x_in), (&mut sin2 as *mut StrmIn).cast(), None, Some(replace_conflict), null_mut(), &mut rp2, &mut rl2, 0), SQLITE_OK);
            let b2 = if rp2.is_null() { Vec::new() } else { let v = std::slice::from_raw_parts(rp2.cast::<u8>(), rl2 as usize).to_vec(); sqlite3_free(rp2); v };

            let mut sin3 = StrmIn { data: &cs, pos: 0, chunk: 5, fail_after: None };
            let mut rp3: *mut c_void = null_mut(); let mut rl3: c_int = 0;
            assert_eq!(sqlite3changeset_apply_v3_strm(db3, Some(x_in), (&mut sin3 as *mut StrmIn).cast(), Some(keep_all), Some(replace_conflict), null_mut(), &mut rp3, &mut rl3, 0), SQLITE_OK);
            let b3 = if rp3.is_null() { Vec::new() } else { let v = std::slice::from_raw_parts(rp3.cast::<u8>(), rl3 as usize).to_vec(); sqlite3_free(rp3); v };

            let r2 = fmt_rows(query_strs(db2, "SELECT id, a, b, c FROM t ORDER BY id"));
            let r3 = fmt_rows(query_strs(db3, "SELECT id, a, b, c FROM t ORDER BY id"));
            sqlite3_close(db2); sqlite3_close(db3);
            format!("reb_eq={} rows_eq={} len={} hash={:x} rows={r2}", b2 == b3, r2 == r3, b2.len(), fnv1a(&b2))
        }
        "strm_changeset_apply_input_errors" => {
            unsafe extern "C" fn keep_all(_ctx: *mut c_void, _it: *mut sqlite3_changeset_iter) -> c_int { 1 }
            let (db, sess) = make_sample_db_and_sess();
            let mut n: c_int = 0; let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            let cs = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
            sqlite3_free(p); sqlite3session_delete(sess);

            let mut sin1 = StrmIn { data: &cs, pos: 0, chunk: 2, fail_after: Some((4, SQLITE_IOERR_READ)) };
            let r1 = sqlite3changeset_apply_strm(db, Some(x_in), (&mut sin1 as *mut StrmIn).cast(), None, Some(omit_conflict), null_mut());
            let mut sin2 = StrmIn { data: &cs, pos: 0, chunk: 2, fail_after: Some((4, SQLITE_ABORT)) };
            let r2 = sqlite3changeset_apply_v2_strm(db, Some(x_in), (&mut sin2 as *mut StrmIn).cast(), None, Some(omit_conflict), null_mut(), null_mut(), null_mut(), 0);
            let mut sin3 = StrmIn { data: &cs, pos: 0, chunk: 2, fail_after: Some((4, SQLITE_CORRUPT)) };
            let r3 = sqlite3changeset_apply_v3_strm(db, Some(x_in), (&mut sin3 as *mut StrmIn).cast(), Some(keep_all), Some(omit_conflict), null_mut(), null_mut(), null_mut(), 0);
            sqlite3_close(db);
            format!("{r1},{r2},{r3}")
        }
        "strm_changegroup_add_and_output_chunks" => {
            let db = open_mem();
            exec_ok(db, "CREATE TABLE t(id INTEGER PRIMARY KEY, v INT);");
            let mut s1: *mut sqlite3_session = null_mut();
            assert_eq!(sqlite3session_create(db, c"main".as_ptr(), &mut s1), SQLITE_OK);
            assert_eq!(sqlite3session_attach(s1, null()), SQLITE_OK);
            exec_ok(db, "INSERT INTO t VALUES(1,10),(2,20);");
            let mut n1: c_int = 0; let mut p1: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(s1, &mut n1, &mut p1), SQLITE_OK);
            let mut cs1 = std::slice::from_raw_parts(p1.cast::<u8>(), n1 as usize).to_vec();
            sqlite3_free(p1); sqlite3session_delete(s1);

            let mut s2: *mut sqlite3_session = null_mut();
            assert_eq!(sqlite3session_create(db, c"main".as_ptr(), &mut s2), SQLITE_OK);
            assert_eq!(sqlite3session_attach(s2, null()), SQLITE_OK);
            exec_ok(db, "UPDATE t SET v=15 WHERE id=1;");
            let mut n2: c_int = 0; let mut p2: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(s2, &mut n2, &mut p2), SQLITE_OK);
            let mut cs2 = std::slice::from_raw_parts(p2.cast::<u8>(), n2 as usize).to_vec();
            sqlite3_free(p2); sqlite3session_delete(s2);
            sqlite3_close(db);

            let mut cg1: *mut sqlite3_changegroup = null_mut();
            assert_eq!(sqlite3changegroup_new(&mut cg1), SQLITE_OK);
            assert_eq!(sqlite3changegroup_add(cg1, cs1.len() as c_int, cs1.as_mut_ptr().cast()), SQLITE_OK);
            assert_eq!(sqlite3changegroup_add(cg1, cs2.len() as c_int, cs2.as_mut_ptr().cast()), SQLITE_OK);
            let mut no: c_int = 0; let mut po: *mut c_void = null_mut();
            assert_eq!(sqlite3changegroup_output(cg1, &mut no, &mut po), SQLITE_OK);
            let non_strm = std::slice::from_raw_parts(po.cast::<u8>(), no as usize).to_vec();
            sqlite3_free(po); sqlite3changegroup_delete(cg1);

            let mut cg2: *mut sqlite3_changegroup = null_mut();
            assert_eq!(sqlite3changegroup_new(&mut cg2), SQLITE_OK);
            let mut in1 = StrmIn { data: &cs1, pos: 0, chunk: 1, fail_after: None };
            let mut in2 = StrmIn { data: &cs2, pos: 0, chunk: 7, fail_after: None };
            assert_eq!(sqlite3changegroup_add_strm(cg2, Some(x_in), (&mut in1 as *mut StrmIn).cast()), SQLITE_OK);
            assert_eq!(sqlite3changegroup_add_strm(cg2, Some(x_in), (&mut in2 as *mut StrmIn).cast()), SQLITE_OK);
            let mut sout = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            assert_eq!(sqlite3changegroup_output_strm(cg2, Some(x_out), (&mut sout as *mut StrmOut).cast()), SQLITE_OK);
            sqlite3changegroup_delete(cg2);

            format!("eq={} len={} hash={:x}", non_strm == sout.buf, non_strm.len(), fnv1a(&non_strm))
        }
        "strm_changegroup_empty_and_errors" => {
            let (db, sess) = make_sample_db_and_sess();
            let mut n: c_int = 0; let mut p: *mut c_void = null_mut();
            assert_eq!(sqlite3session_changeset(sess, &mut n, &mut p), SQLITE_OK);
            let cs = std::slice::from_raw_parts(p.cast::<u8>(), n as usize).to_vec();
            sqlite3_free(p); sqlite3session_delete(sess); sqlite3_close(db);

            let mut cg: *mut sqlite3_changegroup = null_mut();
            assert_eq!(sqlite3changegroup_new(&mut cg), SQLITE_OK);
            let empty: [u8; 0] = [];
            let mut in_empty = StrmIn { data: &empty, pos: 0, chunk: 1, fail_after: None };
            let rc_add0 = sqlite3changegroup_add_strm(cg, Some(x_in), (&mut in_empty as *mut StrmIn).cast());
            let mut sout0 = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            let rc_out0 = sqlite3changegroup_output_strm(cg, Some(x_out), (&mut sout0 as *mut StrmOut).cast());
            let mut in_err = StrmIn { data: &cs, pos: 0, chunk: 2, fail_after: Some((4, SQLITE_IOERR_READ)) };
            let rc_in_err = sqlite3changegroup_add_strm(cg, Some(x_in), (&mut in_err as *mut StrmIn).cast());
            let mut in_ok = StrmIn { data: &cs, pos: 0, chunk: 16, fail_after: None };
            assert_eq!(sqlite3changegroup_add_strm(cg, Some(x_in), (&mut in_ok as *mut StrmIn).cast()), SQLITE_OK);
            let mut sout_err = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: Some((1, SQLITE_IOERR_WRITE)) };
            let rc_out_err = sqlite3changegroup_output_strm(cg, Some(x_out), (&mut sout_err as *mut StrmOut).cast());
            sqlite3changegroup_delete(cg);
            format!("rc={rc_add0},{rc_out0}({}),{rc_in_err},{rc_out_err}", sout0.buf.len())
        }
        "strm_large_changeset_roundtrip" => {
            let db1 = open_mem();
            let db2 = open_mem();
            let schema = "CREATE TABLE a(id INTEGER PRIMARY KEY, txt TEXT, raw BLOB);
                CREATE TABLE b(k1 TEXT, k2 INT, val REAL, PRIMARY KEY(k1, k2)) WITHOUT ROWID;";
            exec_ok(db1, schema);
            exec_ok(db2, schema);

            let mut sess: *mut sqlite3_session = null_mut();
            assert_eq!(sqlite3session_create(db1, c"main".as_ptr(), &mut sess), SQLITE_OK);
            assert_eq!(sqlite3session_attach(sess, null()), SQLITE_OK);
            exec_ok(db1, "WITH RECURSIVE cnt(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM cnt WHERE i<200)
                INSERT INTO a SELECT i, printf('row_%04d_αβγ', i), zeroblob(150) FROM cnt;
                WITH RECURSIVE cnt(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM cnt WHERE i<100)
                INSERT INTO b SELECT printf('k%d', i%10), i, i*0.125 FROM cnt;");

            let mut sout_cs = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            assert_eq!(sqlite3session_changeset_strm(sess, Some(x_out), (&mut sout_cs as *mut StrmOut).cast()), SQLITE_OK);
            sqlite3session_delete(sess);

            let mut in_cg = StrmIn { data: &sout_cs.buf, pos: 0, chunk: 64, fail_after: None };
            let mut cg: *mut sqlite3_changegroup = null_mut();
            assert_eq!(sqlite3changegroup_new(&mut cg), SQLITE_OK);
            assert_eq!(sqlite3changegroup_add_strm(cg, Some(x_in), (&mut in_cg as *mut StrmIn).cast()), SQLITE_OK);
            let mut sout_cg = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            assert_eq!(sqlite3changegroup_output_strm(cg, Some(x_out), (&mut sout_cg as *mut StrmOut).cast()), SQLITE_OK);
            sqlite3changegroup_delete(cg);

            let mut in_app = StrmIn { data: &sout_cg.buf, pos: 0, chunk: 37, fail_after: None };
            assert_eq!(sqlite3changeset_apply_v2_strm(db2, Some(x_in), (&mut in_app as *mut StrmIn).cast(), None, Some(omit_conflict), null_mut(), null_mut(), null_mut(), 0), SQLITE_OK);

            // Now invert via strm and apply to undo everything on db2
            let mut in_inv = StrmIn { data: &sout_cg.buf, pos: 0, chunk: 53, fail_after: None };
            let mut sout_inv = StrmOut { buf: Vec::new(), calls: 0, fail_on_call: None };
            assert_eq!(sqlite3changeset_invert_strm(Some(x_in), (&mut in_inv as *mut StrmIn).cast(), Some(x_out), (&mut sout_inv as *mut StrmOut).cast()), SQLITE_OK);

            let cnt_mid = fmt_rows(query_strs(db2, "SELECT (SELECT count(*) FROM a), (SELECT count(*) FROM b)"));
            let mut in_undo = StrmIn { data: &sout_inv.buf, pos: 0, chunk: 41, fail_after: None };
            assert_eq!(sqlite3changeset_apply_strm(db2, Some(x_in), (&mut in_undo as *mut StrmIn).cast(), None, Some(omit_conflict), null_mut()), SQLITE_OK);
            let cnt_end = fmt_rows(query_strs(db2, "SELECT (SELECT count(*) FROM a), (SELECT count(*) FROM b)"));

            sqlite3_close(db1); sqlite3_close(db2);
            format!("len={} hash={:x} mid={cnt_mid} end={cnt_end}", sout_cs.buf.len(), fnv1a(&sout_cs.buf), )
        }
        _ => return None,
    };
    Some(out)
}
