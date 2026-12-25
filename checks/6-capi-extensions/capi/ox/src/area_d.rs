use crate::util::*;
use ox_sqlite::*;
use std::collections::{BTreeMap, HashMap};
use std::ffi::{CStr, CString};
use std::path::Path;
use std::sync::{Arc, Mutex};

pub const CASES: &[&str] = &[
    "vfs_register_find_unregister",
    "vfs_mem_crud_and_reopen",
    "vfs_short_read_zero_fill",
    "vfs_short_read_partial_page",
    "vfs_error_ioerr_read",
    "vfs_error_write_and_full",
    "vfs_xfilecontrol_custom_and_fcntl",
    "vfs_xtruncate_and_vacuum",
    "vfs_database_file_object",
    "vfs_temp_file_open_null_zname",
    "vfs_uri_open_param_forwarding",
    "vfs_unregister_while_in_use",
    "db_config_all_bool_flags",
    "db_config_maindbname",
    "db_config_invalid_op",
    "txn_state_main_temp_attach",
    "stmt_status_counters",
    "stmt_status_reprepare",
    "db_status_counters",
    "uri_create_filename_and_params",
    "uri_db_filename",
    "str_cmp_icmp_nicmp",
    "str_glob_cases",
    "str_like_cases",
    "keyword_all_and_check",
    "next_stmt_iteration",
    "auto_extension_register_and_cancel",
    "auto_extension_error_on_open",
    "auto_extension_reset",
    "control_version",
    "vfs_deterministic_time_and_random",
    "db_config_more_flags_and_reset_db",
    "vfs_v2_current_time_int64",
];

#[derive(Default)]
struct VfsState {
    files: BTreeMap<String, Vec<u8>>,
    open_names: HashMap<Handle<sqlite3_file>, String>,
    temp_seq: u32,
    journals: Vec<(String, String)>,
    fctl_ops: Vec<i32>,
    truncates: Vec<(String, i64)>,
    uri_log: Vec<String>,
    temp_opens: Vec<i32>,
    persist_wal: i32,
    chunk_size: i32,
    fail_read_from_off: Option<i64>,
    fail_write_from_off: Option<(i64, i32)>,
    partial_read_page2: bool,
}

type VSt = Arc<Mutex<VfsState>>;

fn make_io_methods(st: &VSt) -> sqlite3_io_methods {
    let (s1, s2, s3, s4, s5, s6) = (st.clone(), st.clone(), st.clone(), st.clone(), st.clone(), st.clone());
    sqlite3_io_methods {
        iVersion: 1,
        xClose: Some(Arc::new(move |_l: &mut Library, f: Option<Handle<sqlite3_file>>| {
            s1.lock().unwrap().open_names.remove(&f.unwrap());
            SQLITE_OK
        })),
        xRead: Some(Arc::new(move |_l: &mut Library, f: Option<Handle<sqlite3_file>>, out: &mut [u8], off: i64| {
            let g = s2.lock().unwrap();
            if let Some(fail_off) = g.fail_read_from_off {
                if off >= fail_off {
                    return SQLITE_IOERR_READ;
                }
            }
            let name = g.open_names[&f.unwrap()].clone();
            let data = &g.files[&name];
            let uoff = off as usize;
            if g.partial_read_page2 && uoff >= 1024 && !name.contains("journal") {
                let avail = out.len() - 16;
                let n = data.len().saturating_sub(uoff).min(avail);
                if n > 0 {
                    out[..n].copy_from_slice(&data[uoff..uoff + n]);
                }
                out[n..].fill(0);
                return SQLITE_IOERR_SHORT_READ;
            }
            let n = data.len().saturating_sub(uoff).min(out.len());
            if n > 0 {
                out[..n].copy_from_slice(&data[uoff..uoff + n]);
            }
            if n < out.len() {
                out[n..].fill(0);
                SQLITE_IOERR_SHORT_READ
            } else {
                SQLITE_OK
            }
        })),
        xWrite: Some(Arc::new(move |_l: &mut Library, f: Option<Handle<sqlite3_file>>, src: &[u8], off: i64| {
            let mut g = s3.lock().unwrap();
            if let Some((fail_off, code)) = g.fail_write_from_off {
                if off >= fail_off {
                    return code;
                }
            }
            let name = g.open_names[&f.unwrap()].clone();
            let data = g.files.get_mut(&name).unwrap();
            let uoff = off as usize;
            let end = uoff + src.len();
            if data.len() < end {
                data.resize(end, 0);
            }
            data[uoff..end].copy_from_slice(src);
            SQLITE_OK
        })),
        xTruncate: Some(Arc::new(move |_l: &mut Library, f: Option<Handle<sqlite3_file>>, size: i64| {
            let mut g = s4.lock().unwrap();
            let name = g.open_names[&f.unwrap()].clone();
            g.truncates.push((name.clone(), size));
            g.files.get_mut(&name).unwrap().truncate(size as usize);
            SQLITE_OK
        })),
        xSync: Some(Arc::new(|_l: &mut Library, _f: Option<Handle<sqlite3_file>>, _flags: i32| SQLITE_OK)),
        xFileSize: Some(Arc::new(move |_l: &mut Library, f: Option<Handle<sqlite3_file>>, size: &mut i64| {
            let g = s5.lock().unwrap();
            *size = g.files[&g.open_names[&f.unwrap()]].len() as i64;
            SQLITE_OK
        })),
        xLock: Some(Arc::new(|_l: &mut Library, _f: Option<Handle<sqlite3_file>>, _lock: i32| SQLITE_OK)),
        xUnlock: Some(Arc::new(|_l: &mut Library, _f: Option<Handle<sqlite3_file>>, _lock: i32| SQLITE_OK)),
        xCheckReservedLock: Some(Arc::new(|_l: &mut Library, _f: Option<Handle<sqlite3_file>>, out: &mut i32| {
            *out = 0;
            SQLITE_OK
        })),
        xFileControl: Some(Arc::new(move |l: &mut Library, _f: Option<Handle<sqlite3_file>>, op: i32, arg: Option<Handle<Void>>| {
            let mut g = s6.lock().unwrap();
            g.fctl_ops.push(op);
            if op == SQLITE_FCNTL_PERSIST_WAL {
                let p = arg.unwrap().cast::<i32>();
                let cur = l.get::<i32>(p, 0);
                if cur < 0 {
                    l.set::<i32>(p, 0, g.persist_wal);
                } else {
                    g.persist_wal = cur;
                }
                return SQLITE_OK;
            }
            if op == SQLITE_FCNTL_CHUNK_SIZE {
                let p = arg.unwrap().cast::<i32>();
                g.chunk_size = l.get::<i32>(p, 0);
                return SQLITE_OK;
            }
            SQLITE_NOTFOUND
        })),
        xSectorSize: Some(Arc::new(|_l: &mut Library, _f: Option<Handle<sqlite3_file>>| 512)),
        xDeviceCharacteristics: Some(Arc::new(|_l: &mut Library, _f: Option<Handle<sqlite3_file>>| 0)),
        ..Default::default()
    }
}

fn make_vfs(st: &VSt, io: Handle<sqlite3_io_methods>, name: &CStr) -> sqlite3_vfs {
    let (s1, s2, s3) = (st.clone(), st.clone(), st.clone());
    sqlite3_vfs {
        iVersion: 1,
        szOsFile: <sqlite3_file as Struct>::SIZE as i32,
        mxPathname: 512,
        zName: Some(name.to_owned()),
        xOpen: Some(Arc::new(move |l: &mut Library, _vfs: Option<Handle<sqlite3_vfs>>, z_name: Option<Handle<sqlite3_filename>>, f: Option<Handle<sqlite3_file>>, flags: i32, out_flags: &mut i32| {
            let f = f.unwrap();
            let mut g = s1.lock().unwrap();
            let fname = match z_name {
                None => {
                    g.temp_seq += 1;
                    g.temp_opens.push(flags);
                    format!("temp-{}", g.temp_seq)
                }
                Some(zn) => {
                    let s = l.filename_text(zn).to_string_lossy().into_owned();
                    if flags & SQLITE_OPEN_MAIN_DB != 0 && s.contains("uri_test.db") {
                        let p_foo = l.sqlite3_uri_parameter(zn, c"foo").map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
                        let b_flag = l.sqlite3_uri_boolean(zn, c"flag", 0);
                        let i_num = l.sqlite3_uri_int64(zn, c"num", -1);
                        let mut keys = Vec::new();
                        for k in 0..4 {
                            keys.push(l.sqlite3_uri_key(zn, k).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into()));
                        }
                        let dbn = l.sqlite3_filename_database(zn).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
                        let jrn = l.sqlite3_filename_journal(zn).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
                        let wal = l.sqlite3_filename_wal(zn).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
                        g.uri_log.push(format!("foo={p_foo},flag={b_flag},num={i_num},keys=[{}],db={dbn},j={jrn},w={wal}", keys.join(",")));
                    }
                    if flags & SQLITE_OPEN_MAIN_JOURNAL != 0 {
                        let db_name = match l.sqlite3_database_file_object(zn) {
                            None => "NULL".to_string(),
                            Some(dbf) => g.open_names.get(&dbf).cloned().unwrap_or("?".into()),
                        };
                        g.journals.push((s.clone(), db_name));
                    }
                    s
                }
            };
            g.files.entry(fname.clone()).or_default();
            g.open_names.insert(f, fname);
            l.view_mut(f).set_pMethods(Some(io));
            *out_flags = flags;
            SQLITE_OK
        })),
        xDelete: Some(Arc::new(move |_l: &mut Library, _vfs: Option<Handle<sqlite3_vfs>>, name: Option<&CStr>, _sync: i32| {
            s2.lock().unwrap().files.remove(&name.unwrap().to_string_lossy().into_owned());
            SQLITE_OK
        })),
        xAccess: Some(Arc::new(move |_l: &mut Library, _vfs: Option<Handle<sqlite3_vfs>>, name: Option<&CStr>, _flags: i32, out: &mut i32| {
            *out = s3.lock().unwrap().files.contains_key(&name.unwrap().to_string_lossy().into_owned()) as i32;
            SQLITE_OK
        })),
        xFullPathname: Some(Arc::new(|_l: &mut Library, _vfs: Option<Handle<sqlite3_vfs>>, name: Option<&CStr>, out: &mut [u8]| {
            let b = name.unwrap().to_bytes_with_nul();
            if b.len() > out.len() {
                return SQLITE_CANTOPEN;
            }
            out[..b.len()].copy_from_slice(b);
            SQLITE_OK
        })),
        xRandomness: Some(Arc::new(|_l: &mut Library, _vfs: Option<Handle<sqlite3_vfs>>, out: &mut [u8]| {
            for (i, b) in out.iter_mut().enumerate() {
                *b = (i * 7 + 3) as u8;
            }
            out.len() as i32
        })),
        xSleep: Some(Arc::new(|_l: &mut Library, _vfs: Option<Handle<sqlite3_vfs>>, us: i32| us)),
        xCurrentTime: Some(Arc::new(|_l: &mut Library, _vfs: Option<Handle<sqlite3_vfs>>, p: &mut f64| {
            *p = 2440587.5 + 1.0e9 / 86400.0;
            SQLITE_OK
        })),
        xGetLastError: Some(Arc::new(|_l: &mut Library, _vfs: Option<Handle<sqlite3_vfs>>, _buf: &mut [u8]| 0)),
        ..Default::default()
    }
}

fn auto_ext_a(l: &mut Library, db: Option<Handle<sqlite3>>, _err: &mut Option<CString>) -> i32 {
    let r = l.sqlite3_create_function(
        db.unwrap(),
        c"auto_fn",
        0,
        FunctionFlags::SQLITE_UTF8,
        Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>, _a: &[Handle<sqlite3_value>]| {
            l.sqlite3_result_int(ctx.unwrap(), 111);
        })),
        None,
        None,
    );
    r.map_or_else(|e| e.code, |()| 0)
}

fn auto_ext_b(l: &mut Library, db: Option<Handle<sqlite3>>, _err: &mut Option<CString>) -> i32 {
    let r = l.sqlite3_create_function(
        db.unwrap(),
        c"auto_fn_b",
        0,
        FunctionFlags::SQLITE_UTF8,
        Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>, _a: &[Handle<sqlite3_value>]| {
            l.sqlite3_result_int(ctx.unwrap(), 222);
        })),
        None,
        None,
    );
    r.map_or_else(|e| e.code, |()| 0)
}

fn auto_ext_err(_l: &mut Library, _db: Option<Handle<sqlite3>>, err: &mut Option<CString>) -> i32 {
    *err = Some(c"auto boom".to_owned());
    SQLITE_ERROR
}

pub fn run(case: &str, dir: &Path) -> Option<String> {
    if !CASES.contains(&case) {
        return None;
    }
    let mut l = Library::new();

    let out = match case {
        "vfs_register_find_unregister" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let vfs = l.table(make_vfs(&st, io, c"myvfs"));
            let orig_dflt = l.sqlite3_vfs_find(None);
            let f0 = l.sqlite3_vfs_find(Some("myvfs")).is_some();
            let r1 = l.sqlite3_vfs_register(vfs, 0).map_or_else(|e| e.code, |()| 0);
            let f1 = l.sqlite3_vfs_find(Some("myvfs")) == Some(vfs);
            let d1 = l.sqlite3_vfs_find(None) == orig_dflt;
            let r2 = l.sqlite3_vfs_register(vfs, 1).map_or_else(|e| e.code, |()| 0);
            let d2 = l.sqlite3_vfs_find(None) == Some(vfs);
            let r3 = l.sqlite3_vfs_unregister(vfs).map_or_else(|e| e.code, |()| 0);
            let f3 = l.sqlite3_vfs_find(Some("myvfs")).is_some();
            let d3 = l.sqlite3_vfs_find(None) == orig_dflt;
            format!("{f0},{r1},{f1},{d1},{r2},{d2},{r3},{f3},{d3}")
        }
        "vfs_mem_crud_and_reopen" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let vfs = l.table(make_vfs(&st, io, c"memqa"));
            l.sqlite3_vfs_register(vfs, 0).unwrap();
            let db = l.sqlite3_open_v2(c"test.db", OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE, Some("memqa")).unwrap();
            exec_ok(&mut l, db, "CREATE TABLE t(a INTEGER PRIMARY KEY, b TEXT)");
            exec_ok(&mut l, db, "BEGIN; WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 200) INSERT INTO t(b) SELECT printf('%050d', i) FROM n; COMMIT");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT count(*), sum(length(b)) FROM t"));
            l.sqlite3_close(db).unwrap();
            let (hdr, open_empty) = {
                let g = st.lock().unwrap();
                (g.files["test.db"][..16].to_vec(), g.open_names.is_empty())
            };
            let db2 = l.sqlite3_open_v2(c"test.db", OpenFlags::SQLITE_OPEN_READONLY, Some("memqa")).unwrap();
            let r2 = fmt_rows(query_strs(&mut l, db2, "SELECT count(*), sum(length(b)) FROM t"));
            l.sqlite3_close(db2).unwrap();
            l.sqlite3_vfs_unregister(vfs).unwrap();
            format!("{r1}|{r2}|hdr={}|empty={open_empty}", String::from_utf8_lossy(&hdr[..15]))
        }
        "vfs_short_read_zero_fill" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let vfs = l.table(make_vfs(&st, io, c"memqa"));
            l.sqlite3_vfs_register(vfs, 0).unwrap();
            let db = l.sqlite3_open_v2(c"sr0.db", OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE, Some("memqa")).unwrap();
            exec_ok(&mut l, db, "PRAGMA page_size=512; CREATE TABLE t(x); INSERT INTO t VALUES (1),(2); VACUUM");
            let r = fmt_rows(query_strs(&mut l, db, "PRAGMA integrity_check; SELECT sum(x) FROM t"));
            l.sqlite3_close(db).unwrap();
            l.sqlite3_vfs_unregister(vfs).unwrap();
            r
        }
        "vfs_short_read_partial_page" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let vfs = l.table(make_vfs(&st, io, c"memqa"));
            l.sqlite3_vfs_register(vfs, 0).unwrap();
            let db = l.sqlite3_open_v2(c"srp.db", OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE, Some("memqa")).unwrap();
            exec_ok(&mut l, db, "PRAGMA page_size=1024; CREATE TABLE t(x); INSERT INTO t VALUES (10), (20)");
            l.sqlite3_close(db).unwrap();
            st.lock().unwrap().partial_read_page2 = true;
            let db2 = l.sqlite3_open_v2(c"srp.db", OpenFlags::SQLITE_OPEN_READONLY, Some("memqa")).unwrap();
            let r = fmt_rows(query_strs(&mut l, db2, "SELECT sum(x) FROM t"));
            l.sqlite3_close(db2).unwrap();
            l.sqlite3_vfs_unregister(vfs).unwrap();
            r
        }
        "vfs_error_ioerr_read" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let vfs = l.table(make_vfs(&st, io, c"memqa"));
            l.sqlite3_vfs_register(vfs, 0).unwrap();
            let db = l.sqlite3_open_v2(c"ioe.db", OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE, Some("memqa")).unwrap();
            exec_ok(&mut l, db, "PRAGMA page_size=1024; CREATE TABLE t(a INTEGER PRIMARY KEY, b TEXT); WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 80) INSERT INTO t(b) SELECT printf('%0200d', i) FROM n");
            l.sqlite3_close(db).unwrap();
            st.lock().unwrap().fail_read_from_off = Some(4096);
            let db2 = l.sqlite3_open_v2(c"ioe.db", OpenFlags::SQLITE_OPEN_READONLY, Some("memqa")).unwrap();
            let e = query_strs(&mut l, db2, "SELECT count(*) FROM t").unwrap_err();
            l.sqlite3_close(db2).unwrap();
            l.sqlite3_vfs_unregister(vfs).unwrap();
            e
        }
        "vfs_error_write_and_full" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let vfs = l.table(make_vfs(&st, io, c"memqa"));
            l.sqlite3_vfs_register(vfs, 0).unwrap();
            let db = l.sqlite3_open_v2(c"full.db", OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE, Some("memqa")).unwrap();
            exec_ok(&mut l, db, "PRAGMA page_size=1024; CREATE TABLE t(b TEXT); INSERT INTO t VALUES ('seed')");
            st.lock().unwrap().fail_write_from_off = Some((4096, SQLITE_FULL));
            let e = exec_res(&mut l, db, "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 100) INSERT INTO t SELECT printf('%0200d', i) FROM n").unwrap_err();
            st.lock().unwrap().fail_write_from_off = None;
            let r = fmt_rows(query_strs(&mut l, db, "PRAGMA integrity_check; SELECT count(*) FROM t"));
            l.sqlite3_close(db).unwrap();
            l.sqlite3_vfs_unregister(vfs).unwrap();
            format!("{e}||{r}")
        }
        "vfs_xfilecontrol_custom_and_fcntl" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let vfs = l.table(make_vfs(&st, io, c"memqa"));
            l.sqlite3_vfs_register(vfs, 0).unwrap();
            let db = l.sqlite3_open_v2(c"fc.db", OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE, Some("memqa")).unwrap();
            exec_ok(&mut l, db, "CREATE TABLE t(a)");
            let mut q_pw = (-1i32).to_ne_bytes();
            let rc1 = l.sqlite3_file_control(db, Some("main"), FileControl::SQLITE_FCNTL_PERSIST_WAL, &mut q_pw).map_or_else(|e| e.code, |()| 0);
            let mut set_pw = 1i32.to_ne_bytes();
            let rc2 = l.sqlite3_file_control(db, Some("main"), FileControl::SQLITE_FCNTL_PERSIST_WAL, &mut set_pw).map_or_else(|e| e.code, |()| 0);
            let mut q_pw2 = (-1i32).to_ne_bytes();
            let rc3 = l.sqlite3_file_control(db, Some("main"), FileControl::SQLITE_FCNTL_PERSIST_WAL, &mut q_pw2).map_or_else(|e| e.code, |()| 0);
            let mut cs = 4096i32.to_ne_bytes();
            let rc4 = l.sqlite3_file_control(db, Some("main"), FileControl::SQLITE_FCNTL_CHUNK_SIZE, &mut cs).map_or_else(|e| e.code, |()| 0);
            let rc5 = l.sqlite3_file_control(db, Some("main"), FileControl::SQLITE_FCNTL_SYNC, &mut []).map_or_else(|e| e.code, |()| 0);
            let (pw_st, cs_st, saw_pw, saw_cs) = {
                let g = st.lock().unwrap();
                (g.persist_wal, g.chunk_size, g.fctl_ops.contains(&SQLITE_FCNTL_PERSIST_WAL), g.fctl_ops.contains(&SQLITE_FCNTL_CHUNK_SIZE))
            };
            l.sqlite3_close(db).unwrap();
            l.sqlite3_vfs_unregister(vfs).unwrap();
            format!("{rc1}/{},{rc2},{rc3}/{},{rc4},{rc5}|st={pw_st},{cs_st},{saw_pw},{saw_cs}", i32::from_ne_bytes(q_pw), i32::from_ne_bytes(q_pw2))
        }
        "vfs_xtruncate_and_vacuum" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let vfs = l.table(make_vfs(&st, io, c"memqa"));
            l.sqlite3_vfs_register(vfs, 0).unwrap();
            let db = l.sqlite3_open_v2(c"tr.db", OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE, Some("memqa")).unwrap();
            exec_ok(&mut l, db, "PRAGMA auto_vacuum=FULL; CREATE TABLE t(b TEXT); WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 200) INSERT INTO t SELECT printf('%0200d', i) FROM n");
            let sz1 = st.lock().unwrap().files["tr.db"].len();
            exec_ok(&mut l, db, "DELETE FROM t; VACUUM");
            let (sz2, tcnt) = {
                let g = st.lock().unwrap();
                (g.files["tr.db"].len(), g.truncates.iter().filter(|(n, _)| n == "tr.db").count())
            };
            l.sqlite3_close(db).unwrap();
            l.sqlite3_vfs_unregister(vfs).unwrap();
            format!("shrunk={}:tcnt>0={}", sz2 < sz1, tcnt > 0)
        }
        "vfs_database_file_object" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let vfs = l.table(make_vfs(&st, io, c"memqa"));
            l.sqlite3_vfs_register(vfs, 0).unwrap();
            let db = l.sqlite3_open_v2(c"jrn.db", OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE, Some("memqa")).unwrap();
            exec_ok(&mut l, db, "CREATE TABLE t(a); INSERT INTO t VALUES (1)");
            l.sqlite3_close(db).unwrap();
            l.sqlite3_vfs_unregister(vfs).unwrap();
            let j = &st.lock().unwrap().journals;
            format!("nonempty={}:all_match={}", !j.is_empty(), j.iter().all(|(jn, dn)| jn == "jrn.db-journal" && dn == "jrn.db"))
        }
        "vfs_temp_file_open_null_zname" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let vfs = l.table(make_vfs(&st, io, c"memqa"));
            l.sqlite3_vfs_register(vfs, 0).unwrap();
            let db = l.sqlite3_open_v2(c"tmp.db", OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE, Some("memqa")).unwrap();
            exec_ok(&mut l, db, "PRAGMA temp_store = FILE; CREATE TEMP TABLE tt(x TEXT); WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 300) INSERT INTO tt SELECT printf('%0200d', i) FROM n");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT count(*) FROM tt"));
            l.sqlite3_close(db).unwrap();
            l.sqlite3_vfs_unregister(vfs).unwrap();
            let g = st.lock().unwrap();
            let cnt = g.temp_opens.len();
            let del_on_close = g.temp_opens.iter().all(|f| f & SQLITE_OPEN_DELETEONCLOSE != 0);
            format!("{r}:temp_opens>0={}:del={del_on_close}", cnt > 0)
        }
        "vfs_uri_open_param_forwarding" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let vfs = l.table(make_vfs(&st, io, c"memqa"));
            l.sqlite3_vfs_register(vfs, 0).unwrap();
            let db = l.sqlite3_open_v2(
                c"file:uri_test.db?foo=bar&flag=true&num=42",
                OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_URI,
                Some("memqa"),
            ).unwrap();
            exec_ok(&mut l, db, "CREATE TABLE t(a)");
            l.sqlite3_close(db).unwrap();
            l.sqlite3_vfs_unregister(vfs).unwrap();
            let out = st.lock().unwrap().uri_log.join(";");
            out
        }
        "vfs_unregister_while_in_use" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let vfs = l.table(make_vfs(&st, io, c"memqa"));
            l.sqlite3_vfs_register(vfs, 0).unwrap();
            let db = l.sqlite3_open_v2(c"unreg.db", OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE, Some("memqa")).unwrap();
            exec_ok(&mut l, db, "CREATE TABLE t(x); INSERT INTO t VALUES (1)");
            let rc_u = l.sqlite3_vfs_unregister(vfs).map_or_else(|e| e.code, |()| 0);
            let found = l.sqlite3_vfs_find(Some("memqa")).is_some();
            exec_ok(&mut l, db, "INSERT INTO t VALUES (2)");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT sum(x) FROM t"));
            l.sqlite3_close(db).unwrap();
            format!("{rc_u},{found}:{r}")
        }
        "db_config_all_bool_flags" => {
            let db = open_mem(&mut l);
            let ops = [
                DbConfig::SQLITE_DBCONFIG_ENABLE_FKEY,
                DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER,
                DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW,
                DbConfig::SQLITE_DBCONFIG_DEFENSIVE,
                DbConfig::SQLITE_DBCONFIG_DQS_DML,
                DbConfig::SQLITE_DBCONFIG_DQS_DDL,
                DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA,
                DbConfig::SQLITE_DBCONFIG_REVERSE_SCANORDER,
                DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG,
                DbConfig::SQLITE_DBCONFIG_LEGACY_ALTER_TABLE,
            ];
            let mut init = Vec::new();
            for op in ops {
                let mut cur = -9i32;
                let rc = l.sqlite3_db_config(db, op, &mut [Arg::Int(-1), Arg::OutInt(&mut cur)]).map_or_else(|e| e.code, |()| 0);
                init.push(format!("{}=({rc},{cur})", op.0));
            }
            exec_ok(&mut l, db, "CREATE TABLE p(id INT PRIMARY KEY); CREATE TABLE c(pid INT REFERENCES p(id)); CREATE TABLE log(x); CREATE TRIGGER tr AFTER INSERT ON p BEGIN INSERT INTO log VALUES (NEW.id); END; CREATE VIEW v AS SELECT 42 AS k");
            let mut out_v = -1i32;
            l.sqlite3_db_config(db, DbConfig::SQLITE_DBCONFIG_ENABLE_FKEY, &mut [Arg::Int(0), Arg::OutInt(&mut out_v)]).unwrap();
            let fk0 = exec_res(&mut l, db, "INSERT INTO c VALUES (999)").is_ok();
            l.sqlite3_db_config(db, DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, &mut [Arg::Int(0), Arg::OutInt(&mut out_v)]).unwrap();
            exec_ok(&mut l, db, "INSERT INTO p VALUES (1)");
            let tr0 = fmt_rows(query_strs(&mut l, db, "SELECT count(*) FROM log"));
            l.sqlite3_db_config(db, DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW, &mut [Arg::Int(0), Arg::OutInt(&mut out_v)]).unwrap();
            let vw0 = query_strs(&mut l, db, "SELECT * FROM v").unwrap_err();
            l.sqlite3_db_config(db, DbConfig::SQLITE_DBCONFIG_DQS_DML, &mut [Arg::Int(0), Arg::OutInt(&mut out_v)]).unwrap();
            let dqs0 = query_strs(&mut l, db, "SELECT \"hello\"").unwrap_err();
            l.sqlite3_db_config(db, DbConfig::SQLITE_DBCONFIG_DEFENSIVE, &mut [Arg::Int(1), Arg::OutInt(&mut out_v)]).unwrap();
            let def1 = exec_res(&mut l, db, "PRAGMA writable_schema=ON; DELETE FROM sqlite_schema WHERE 0").unwrap_err();
            l.sqlite3_db_config(db, DbConfig::SQLITE_DBCONFIG_REVERSE_SCANORDER, &mut [Arg::Int(1), Arg::OutInt(&mut out_v)]).unwrap();
            exec_ok(&mut l, db, "CREATE TABLE s(a); INSERT INTO s VALUES (1), (2), (3)");
            let rev = fmt_rows(query_strs(&mut l, db, "SELECT a FROM s"));
            let _ = l.sqlite3_close(db);
            format!("init=[{}]|fk0={fk0},tr0={tr0},vw0={vw0},dqs0={dqs0},def1={def1},rev={rev}", init.join(","))
        }
        "db_config_maindbname" => {
            let db = open_mem(&mut l);
            exec_ok(&mut l, db, "CREATE TABLE t(x); INSERT INTO t VALUES (99)");
            let rc = l.sqlite3_db_config(db, DbConfig::SQLITE_DBCONFIG_MAINDBNAME, &mut [Arg::Text(c"custom_main")]).map_or_else(|e| e.code, |()| 0);
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT x FROM custom_main.t"));
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT seq, name FROM pragma_database_list"));
            let _ = l.sqlite3_close(db);
            format!("{rc}:{r1}:{r2}")
        }
        "db_config_invalid_op" => {
            let db = open_mem(&mut l);
            let mut cur = -1i32;
            let rc = l.sqlite3_db_config(db, DbConfig(999999), &mut [Arg::Int(0), Arg::OutInt(&mut cur)]).map_or_else(|e| e.code, |()| 0);
            let e = l.sqlite3_errcode(db).0;
            let m = l.sqlite3_errmsg(db).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
            let _ = l.sqlite3_close(db);
            format!("{rc}:{e}:{m}")
        }
        "txn_state_main_temp_attach" => {
            let db = open_mem(&mut l);
            exec_ok(&mut l, db, "CREATE TABLE t(x); CREATE TEMP TABLE tt(x); ATTACH ':memory:' AS aux; CREATE TABLE aux.ta(x)");
            let snap = |l: &mut Library, db: Handle<sqlite3>| -> String {
                let s0 = l.sqlite3_txn_state(db, None).0;
                let sm = l.sqlite3_txn_state(db, Some("main")).0;
                let st = l.sqlite3_txn_state(db, Some("temp")).0;
                let sa = l.sqlite3_txn_state(db, Some("aux")).0;
                let sb = l.sqlite3_txn_state(db, Some("nope")).0;
                format!("{s0},{sm},{st},{sa},{sb}")
            };
            let t0 = snap(&mut l, db);
            exec_ok(&mut l, db, "BEGIN");
            let t1 = snap(&mut l, db);
            let _ = query_strs(&mut l, db, "SELECT count(*) FROM t");
            let t2 = snap(&mut l, db);
            exec_ok(&mut l, db, "INSERT INTO aux.ta VALUES (1)");
            let t3 = snap(&mut l, db);
            exec_ok(&mut l, db, "INSERT INTO t VALUES (2)");
            let t4 = snap(&mut l, db);
            exec_ok(&mut l, db, "SAVEPOINT sp1; INSERT INTO tt VALUES (3)");
            let t5 = snap(&mut l, db);
            exec_ok(&mut l, db, "ROLLBACK");
            let t6 = snap(&mut l, db);
            exec_ok(&mut l, db, "BEGIN IMMEDIATE");
            let t7 = snap(&mut l, db);
            exec_ok(&mut l, db, "COMMIT");
            let t8 = snap(&mut l, db);
            let _ = l.sqlite3_close(db);
            format!("{t0}|{t1}|{t2}|{t3}|{t4}|{t5}|{t6}|{t7}|{t8}")
        }
        "stmt_status_counters" => {
            let db = open_mem(&mut l);
            exec_ok(&mut l, db, "CREATE TABLE a(k, v); CREATE TABLE b(k); WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 20) INSERT INTO a SELECT i, i FROM n; INSERT INTO b VALUES (5), (10)");
            let st = l.sqlite3_prepare_v2(db, Some(b"SELECT a.k FROM a JOIN b ON a.k = b.k ORDER BY a.v DESC")).unwrap().0.unwrap();
            while l.sqlite3_step(st) == Ok(Step::Row) {}
            let ops = [
                StmtStatus::SQLITE_STMTSTATUS_FULLSCAN_STEP,
                StmtStatus::SQLITE_STMTSTATUS_SORT,
                StmtStatus::SQLITE_STMTSTATUS_AUTOINDEX,
                StmtStatus::SQLITE_STMTSTATUS_VM_STEP,
                StmtStatus::SQLITE_STMTSTATUS_RUN,
            ];
            let mut v1 = Vec::new();
            for op in ops {
                v1.push(format!("{}={}", op.0, l.sqlite3_stmt_status(st, op, 0)));
            }
            let mem_pos = l.sqlite3_stmt_status(st, StmtStatus::SQLITE_STMTSTATUS_MEMUSED, 0) > 0;
            let mut v2 = Vec::new();
            for op in ops {
                let before = l.sqlite3_stmt_status(st, op, 1);
                let after = l.sqlite3_stmt_status(st, op, 0);
                v2.push(format!("{}={before}->{after}", op.0));
            }
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            format!("{}|mem>0={mem_pos}|{}", v1.join(","), v2.join(","))
        }
        "stmt_status_reprepare" => {
            let db = open_mem(&mut l);
            exec_ok(&mut l, db, "CREATE TABLE t(a INT); INSERT INTO t VALUES (1)");
            let st = l.sqlite3_prepare_v2(db, Some(b"SELECT a FROM t")).unwrap().0.unwrap();
            exec_ok(&mut l, db, "ALTER TABLE t ADD COLUMN b INT DEFAULT 2");
            assert_eq!(l.sqlite3_step(st), Ok(Step::Row));
            let r1 = l.sqlite3_stmt_status(st, StmtStatus::SQLITE_STMTSTATUS_REPREPARE, 1);
            let r2 = l.sqlite3_stmt_status(st, StmtStatus::SQLITE_STMTSTATUS_REPREPARE, 0);
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            format!("{r1}->{r2}")
        }
        "db_status_counters" => {
            let db = open_mem(&mut l);
            exec_ok(&mut l, db, "CREATE TABLE p(id INT PRIMARY KEY); CREATE TABLE c(pid INT REFERENCES p(id) DEFERRABLE INITIALLY DEFERRED); BEGIN; INSERT INTO c VALUES (99)");
            let (rc_fk, cur, hi) = match l.sqlite3_db_status(db, DbStatus::SQLITE_DBSTATUS_DEFERRED_FKS, 0) {
                Ok((c, h)) => (0, c, h),
                Err(e) => (e.code, -1, -1),
            };
            let (rc_sch, sch_pos) = match l.sqlite3_db_status64(db, DbStatus::SQLITE_DBSTATUS_SCHEMA_USED, 0) {
                Ok((c, h)) => (0, c > 0 && h >= c),
                Err(e) => (e.code, false),
            };
            let (rc_cu, cu_pos) = match l.sqlite3_db_status64(db, DbStatus::SQLITE_DBSTATUS_CACHE_USED, 0) {
                Ok((c, _)) => (0, c > 0),
                Err(e) => (e.code, false),
            };
            let (rc_hit, hit_ok) = match l.sqlite3_db_status(db, DbStatus::SQLITE_DBSTATUS_CACHE_HIT, 1) {
                Ok((c, _)) => (0, c >= 0),
                Err(e) => (e.code, false),
            };
            let rc_bad = l.sqlite3_db_status(db, DbStatus(-1), 0).map_or_else(|e| e.code, |_| 0);
            exec_ok(&mut l, db, "ROLLBACK");
            let _ = l.sqlite3_close(db);
            format!("fk=({rc_fk},{cur},{hi}),sch=({rc_sch},{sch_pos}),cu=({rc_cu},{cu_pos}),hit=({rc_hit},{hit_ok}),bad={rc_bad}")
        }
        "uri_create_filename_and_params" => {
            let f = l.sqlite3_create_filename(
                c"/tmp/x.db",
                c"/tmp/x.db-journal",
                c"/tmp/x.db-wal",
                4,
                &[c"cache", c"shared", c"b1", c"yes", c"b0", c"false", c"n", c"-1234567890123"],
            ).unwrap();
            let dbn = l.sqlite3_filename_database(f).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
            let jrn = l.sqlite3_filename_journal(f).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
            let wal = l.sqlite3_filename_wal(f).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
            let p_c = l.sqlite3_uri_parameter(f, c"cache").map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let p_m = l.sqlite3_uri_parameter(f, c"miss").map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let b1 = l.sqlite3_uri_boolean(f, c"b1", 0);
            let b0 = l.sqlite3_uri_boolean(f, c"b0", 1);
            let bm = l.sqlite3_uri_boolean(f, c"miss", 1);
            let n = l.sqlite3_uri_int64(f, c"n", 0);
            let nm = l.sqlite3_uri_int64(f, c"miss", 99);
            let k0 = l.sqlite3_uri_key(f, 0).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let k3 = l.sqlite3_uri_key(f, 3).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let k4 = l.sqlite3_uri_key(f, 4).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let km = l.sqlite3_uri_key(f, -1).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            l.sqlite3_free_filename(f);
            format!("{dbn}|{jrn}|{wal}|{p_c}|{p_m}|{b1},{b0},{bm}|{n},{nm}|{k0},{k3},{k4},{km}")
        }
        "uri_db_filename" => {
            let db = open_mem(&mut l);
            let s_mem = match l.sqlite3_db_filename(db, c"main") {
                None => "NULL".into(),
                Some(f) => l.filename_text(f).to_string_lossy().into_owned(),
            };
            let s_bad = match l.sqlite3_db_filename(db, c"nope") {
                None => "NULL".into(),
                Some(f) => l.filename_text(f).to_string_lossy().into_owned(),
            };
            let p = dir.join("uri_f.db");
            let uri = CString::new(format!("file:{}?mode=rwc&cache=private", p.display())).unwrap();
            let db2 = l.sqlite3_open_v2(&uri, OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_URI, None).unwrap();
            let f2 = l.sqlite3_db_filename(db2, c"main").unwrap();
            let cp = l.sqlite3_uri_parameter(f2, c"cache").map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let mp = l.sqlite3_uri_parameter(f2, c"mode").map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let dbn = l.sqlite3_filename_database(f2).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let _ = l.sqlite3_close(db2);
            let _ = l.sqlite3_close(db);
            format!("{s_mem}|{s_bad}|cache={cp},mode={mp},db={dbn}")
        }
        "str_cmp_icmp_nicmp" => {
            let a = [
                l.sqlite3_stricmp(c"abc", c"ABC"),
                l.sqlite3_stricmp(c"abc", c"abd"),
                l.sqlite3_stricmp(c"ab", c"abc"),
                l.sqlite3_stricmp(c"", c""),
                l.sqlite3_stricmp("É", "é"),
                l.sqlite3_strnicmp(c"abc", c"ABD", 2),
                l.sqlite3_strnicmp(c"abc", c"ABD", 3),
                l.sqlite3_strnicmp(c"abc", c"xyz", 0),
                l.sqlite3_strnicmp(c"abc", c"ABC", -1),
            ];
            a.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")
        }
        "str_glob_cases" => {
            let cases = [
                ("a*c", "abc"),
                ("a?c", "aXc"),
                ("[a-z]*", "m9"),
                ("[^0-9]", "5"),
                ("[!a]", "b"),
                ("[]]", "]"),
                ("*", ""),
                ("", ""),
                ("A", "a"),
                ("hé*", "héllo"),
            ];
            cases.iter().map(|(p, s)| l.sqlite3_strglob(*p, *s).to_string()).collect::<Vec<_>>().join(",")
        }
        "str_like_cases" => {
            let cases: &[(&str, &str, u32)] = &[
                ("%bc", "ABC", 0),
                ("a_c", "A_C", 0),
                ("a\\%b", "a%b", b'\\' as u32),
                ("a!_b", "a_b", b'!' as u32),
                ("a\\", "a\\", b'\\' as u32),
                ("é%", "É", 0),
                ("a☃%b", "a%b", 0x2603),
            ];
            cases.iter().map(|(p, s, e)| l.sqlite3_strlike(*p, *s, *e).to_string()).collect::<Vec<_>>().join(",")
        }
        "keyword_all_and_check" => {
            let n = l.sqlite3_keyword_count();
            let mut kws = Vec::new();
            for i in 0..n {
                let b = l.sqlite3_keyword_name(i).unwrap().unwrap();
                kws.push(std::str::from_utf8(b).unwrap().to_string());
            }
            let rc_neg = l.sqlite3_keyword_name(-1).map_or_else(|e| e.code, |_| 0);
            let rc_oob = l.sqlite3_keyword_name(n).map_or_else(|e| e.code, |_| 0);
            let chk = [
                l.sqlite3_keyword_check(c"SELECT", 6),
                l.sqlite3_keyword_check(c"select", 6),
                l.sqlite3_keyword_check(c"SELECTX", 6),
                l.sqlite3_keyword_check(c"SELECTX", 7),
                l.sqlite3_keyword_check(c"notkw", 5),
                l.sqlite3_keyword_check(c"", 0),
                l.sqlite3_keyword_check(c"SELECT", -1),
            ];
            format!("n={n}:has_select={}:neg={rc_neg},oob={rc_oob}:chk={}", kws.iter().any(|k| k == "SELECT"), chk.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))
        }
        "next_stmt_iteration" => {
            let db = open_mem(&mut l);
            let s1 = l.sqlite3_prepare_v2(db, Some(b"SELECT 1")).unwrap().0.unwrap();
            let s2 = l.sqlite3_prepare_v2(db, Some(b"SELECT 2")).unwrap().0.unwrap();
            let s3 = l.sqlite3_prepare_v2(db, Some(b"SELECT 3")).unwrap().0.unwrap();
            let mut l1 = Vec::new();
            let mut cur = l.sqlite3_next_stmt(db, None);
            while let Some(st) = cur {
                l1.push(l.sqlite3_sql(st).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default());
                cur = l.sqlite3_next_stmt(db, Some(st));
            }
            l.sqlite3_finalize(s2).unwrap();
            let mut l2 = Vec::new();
            let mut cur = l.sqlite3_next_stmt(db, None);
            while let Some(st) = cur {
                l2.push(l.sqlite3_sql(st).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default());
                cur = l.sqlite3_next_stmt(db, Some(st));
            }
            l.sqlite3_finalize(s1).unwrap();
            l.sqlite3_finalize(s3).unwrap();
            let empty = l.sqlite3_next_stmt(db, None).is_none();
            let _ = l.sqlite3_close(db);
            format!("[{}]|[{}]|{empty}", l1.join(","), l2.join(","))
        }
        "auto_extension_register_and_cancel" => {
            l.sqlite3_reset_auto_extension();
            let rc1 = l.sqlite3_auto_extension(Some(auto_ext_a)).map_or_else(|e| e.code, |()| 0);
            let db1 = open_mem(&mut l);
            let r1 = fmt_rows(query_strs(&mut l, db1, "SELECT auto_fn()"));
            let _ = l.sqlite3_close(db1);
            let c1 = l.sqlite3_cancel_auto_extension(Some(auto_ext_a));
            let c2 = l.sqlite3_cancel_auto_extension(Some(auto_ext_a));
            let db2 = open_mem(&mut l);
            let r2 = query_strs(&mut l, db2, "SELECT auto_fn()").unwrap_err();
            let _ = l.sqlite3_close(db2);
            l.sqlite3_reset_auto_extension();
            format!("{rc1}:{r1}|{c1},{c2}|{r2}")
        }
        "auto_extension_error_on_open" => {
            l.sqlite3_reset_auto_extension();
            l.sqlite3_auto_extension(Some(auto_ext_err)).unwrap();
            let e = l.sqlite3_open(c":memory:").map_err(|e| fmt_ox_err(&e)).unwrap_err();
            l.sqlite3_reset_auto_extension();
            e
        }
        "auto_extension_reset" => {
            l.sqlite3_reset_auto_extension();
            l.sqlite3_auto_extension(Some(auto_ext_a)).unwrap();
            l.sqlite3_auto_extension(Some(auto_ext_b)).unwrap();
            let db1 = open_mem(&mut l);
            let r1 = fmt_rows(query_strs(&mut l, db1, "SELECT auto_fn(), auto_fn_b()"));
            let _ = l.sqlite3_close(db1);
            l.sqlite3_reset_auto_extension();
            let db2 = open_mem(&mut l);
            let r2 = query_strs(&mut l, db2, "SELECT auto_fn()").unwrap_err();
            let _ = l.sqlite3_close(db2);
            format!("{r1}|{r2}")
        }
        "control_version" => {
            let v = l.sqlite3_libversion().map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
            let n = l.sqlite3_libversion_number();
            let sid = l.sqlite3_sourceid().map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
            format!("{v}|{n}|{sid}")
        }
        "vfs_deterministic_time_and_random" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let vfs = l.table(make_vfs(&st, io, c"memqa"));
            l.sqlite3_vfs_register(vfs, 1).unwrap();
            let db = l.sqlite3_open_v2(c"dt.db", OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE, Some("memqa")).unwrap();
            let r = fmt_rows(query_strs(&mut l, db, "SELECT unixepoch('now'), datetime('now'), hex(randomblob(8)), random()"));
            l.sqlite3_close(db).unwrap();
            l.sqlite3_vfs_unregister(vfs).unwrap();
            r
        }
        "db_config_more_flags_and_reset_db" => {
            let db = open_mem(&mut l);
            exec_ok(&mut l, db, "CREATE TABLE t(x); INSERT INTO t VALUES (1); CREATE TRIGGER tr AFTER INSERT ON t BEGIN SELECT 1; END;");
            let mut res = Vec::new();
            for op in [
                DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG,
                DbConfig::SQLITE_DBCONFIG_TRIGGER_EQP,
                DbConfig::SQLITE_DBCONFIG_LEGACY_ALTER_TABLE,
                DbConfig::SQLITE_DBCONFIG_STMT_SCANSTATUS,
            ] {
                let mut cur = -1i32;
                let rc1 = l.sqlite3_db_config(db, op, &mut [Arg::Int(-1), Arg::OutInt(&mut cur)]).map_or_else(|e| e.code, |()| 0);
                let mut nxt = -1i32;
                let rc2 = l.sqlite3_db_config(db, op, &mut [Arg::Int(if cur == 0 { 1 } else { 0 }), Arg::OutInt(&mut nxt)]).map_or_else(|e| e.code, |()| 0);
                res.push(format!("{}=({rc1},{cur}->{rc2},{nxt})", op.0));
            }
            let mut ws = -1i32;
            let rc_ws = l.sqlite3_db_config(db, DbConfig::SQLITE_DBCONFIG_WRITABLE_SCHEMA, &mut [Arg::Int(1), Arg::OutInt(&mut ws)]).map_or_else(|e| e.code, |()| 0);
            let upd_sm = exec_res(&mut l, db, "UPDATE sqlite_schema SET name = name WHERE 0");
            let rc_ws0 = l.sqlite3_db_config(db, DbConfig::SQLITE_DBCONFIG_WRITABLE_SCHEMA, &mut [Arg::Int(0), Arg::OutInt(&mut ws)]).map_or_else(|e| e.code, |()| 0);
            let mut rst = -1i32;
            let rc_rst = l.sqlite3_db_config(db, DbConfig::SQLITE_DBCONFIG_RESET_DATABASE, &mut [Arg::Int(1), Arg::OutInt(&mut rst)]).map_or_else(|e| e.code, |()| 0);
            exec_ok(&mut l, db, "VACUUM");
            let _ = l.sqlite3_db_config(db, DbConfig::SQLITE_DBCONFIG_RESET_DATABASE, &mut [Arg::Int(0), Arg::OutInt(&mut rst)]);
            let after = fmt_rows(query_strs(&mut l, db, "SELECT count(*) FROM sqlite_schema"));
            let _ = l.sqlite3_close(db);
            format!("{}|ws={rc_ws},{upd_sm:?},{rc_ws0}|rst={rc_rst},{after}", res.join(","))
        }
        "vfs_v2_current_time_int64" => {
            let st: VSt = Default::default();
            let io = l.table(make_io_methods(&st));
            let mut v = make_vfs(&st, io, c"memqa2");
            v.iVersion = 2;
            v.xCurrentTimeInt64 = Some(Arc::new(|_l: &mut Library, _vfs: Option<Handle<sqlite3_vfs>>, p: &mut i64| {
                *p = 212_602_461_296_789;
                SQLITE_OK
            }));
            let vfs = l.table(v);
            l.sqlite3_vfs_register(vfs, 0).unwrap();
            let db = l.sqlite3_open_v2(c"v2.db", OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE, Some("memqa2")).unwrap();
            let r = fmt_rows(query_strs(&mut l, db, "SELECT datetime('now', 'subsec'), unixepoch('now', 'subsec')"));
            l.sqlite3_close(db).unwrap();
            l.sqlite3_vfs_unregister(vfs).unwrap();
            r
        }
        _ => unreachable!(),
    };
    Some(out)
}
