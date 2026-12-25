use crate::c_ext::*;
use crate::util::*;
use libsqlite3_sys::*;
use std::collections::{BTreeMap, HashMap};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Mutex;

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
    open_names: HashMap<usize, String>,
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

static VFS_STATE: Mutex<Option<VfsState>> = Mutex::new(None);
fn with_vfs<R>(f: impl FnOnce(&mut VfsState) -> R) -> R {
    let mut g = VFS_STATE.lock().unwrap();
    f(g.get_or_insert_with(VfsState::default))
}

#[repr(C)]
struct MemFile {
    base: sqlite3_file,
}

unsafe extern "C" fn io_close(f: *mut sqlite3_file) -> c_int {
    with_vfs(|st| {
        st.open_names.remove(&(f as usize));
    });
    SQLITE_OK
}

unsafe extern "C" fn io_read(f: *mut sqlite3_file, buf: *mut c_void, amt: c_int, off: i64) -> c_int {
    with_vfs(|st| {
        if let Some(fail_off) = st.fail_read_from_off {
            if off >= fail_off {
                return SQLITE_IOERR_READ;
            }
        }
        let name = st.open_names[&(f as usize)].clone();
        let data = &st.files[&name];
        let out = std::slice::from_raw_parts_mut(buf.cast::<u8>(), amt as usize);
        let uoff = off as usize;
        if st.partial_read_page2 && uoff >= 1024 && !name.contains("journal") {
            let avail = amt as usize - 16;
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
    })
}

unsafe extern "C" fn io_write(f: *mut sqlite3_file, buf: *const c_void, amt: c_int, off: i64) -> c_int {
    with_vfs(|st| {
        if let Some((fail_off, code)) = st.fail_write_from_off {
            if off >= fail_off {
                return code;
            }
        }
        let name = st.open_names[&(f as usize)].clone();
        let data = st.files.get_mut(&name).unwrap();
        let src = std::slice::from_raw_parts(buf.cast::<u8>(), amt as usize);
        let uoff = off as usize;
        let end = uoff + src.len();
        if data.len() < end {
            data.resize(end, 0);
        }
        data[uoff..end].copy_from_slice(src);
        SQLITE_OK
    })
}

unsafe extern "C" fn io_truncate(f: *mut sqlite3_file, size: i64) -> c_int {
    with_vfs(|st| {
        let name = st.open_names[&(f as usize)].clone();
        st.truncates.push((name.clone(), size));
        st.files.get_mut(&name).unwrap().truncate(size as usize);
        SQLITE_OK
    })
}

unsafe extern "C" fn io_sync(_f: *mut sqlite3_file, _flags: c_int) -> c_int {
    SQLITE_OK
}

unsafe extern "C" fn io_file_size(f: *mut sqlite3_file, p_size: *mut i64) -> c_int {
    with_vfs(|st| {
        let name = &st.open_names[&(f as usize)];
        *p_size = st.files[name].len() as i64;
        SQLITE_OK
    })
}

unsafe extern "C" fn io_lock(_f: *mut sqlite3_file, _lock: c_int) -> c_int {
    SQLITE_OK
}
unsafe extern "C" fn io_unlock(_f: *mut sqlite3_file, _lock: c_int) -> c_int {
    SQLITE_OK
}
unsafe extern "C" fn io_check_reserved(_f: *mut sqlite3_file, p_res: *mut c_int) -> c_int {
    *p_res = 0;
    SQLITE_OK
}

unsafe extern "C" fn io_file_control(_f: *mut sqlite3_file, op: c_int, p_arg: *mut c_void) -> c_int {
    with_vfs(|st| {
        st.fctl_ops.push(op);
        if op == SQLITE_FCNTL_PERSIST_WAL {
            let p = p_arg.cast::<c_int>();
            if *p < 0 {
                *p = st.persist_wal;
            } else {
                st.persist_wal = *p;
            }
            return SQLITE_OK;
        }
        if op == SQLITE_FCNTL_CHUNK_SIZE {
            st.chunk_size = *(p_arg.cast::<c_int>());
            return SQLITE_OK;
        }
        SQLITE_NOTFOUND
    })
}

unsafe extern "C" fn io_sector_size(_f: *mut sqlite3_file) -> c_int {
    512
}
unsafe extern "C" fn io_dev_chars(_f: *mut sqlite3_file) -> c_int {
    0
}

static IO_METHODS: sqlite3_io_methods = sqlite3_io_methods {
    iVersion: 1,
    xClose: Some(io_close),
    xRead: Some(io_read),
    xWrite: Some(io_write),
    xTruncate: Some(io_truncate),
    xSync: Some(io_sync),
    xFileSize: Some(io_file_size),
    xLock: Some(io_lock),
    xUnlock: Some(io_unlock),
    xCheckReservedLock: Some(io_check_reserved),
    xFileControl: Some(io_file_control),
    xSectorSize: Some(io_sector_size),
    xDeviceCharacteristics: Some(io_dev_chars),
    xShmMap: None,
    xShmLock: None,
    xShmBarrier: None,
    xShmUnmap: None,
    xFetch: None,
    xUnfetch: None,
};

unsafe extern "C" fn vfs_open(
    _vfs: *mut sqlite3_vfs,
    z_name: sqlite3_filename,
    file: *mut sqlite3_file,
    flags: c_int,
    p_out_flags: *mut c_int,
) -> c_int {
    with_vfs(|st| {
        let name = if z_name.is_null() {
            st.temp_seq += 1;
            st.temp_opens.push(flags);
            format!("temp-{}", st.temp_seq)
        } else {
            let s = CStr::from_ptr(z_name).to_string_lossy().into_owned();
            if flags & SQLITE_OPEN_MAIN_DB != 0 && s.contains("uri_test.db") {
                let p_foo = cstr_opt(sqlite3_uri_parameter(z_name, c"foo".as_ptr())).unwrap_or("None".into());
                let b_flag = sqlite3_uri_boolean(z_name, c"flag".as_ptr(), 0);
                let i_num = sqlite3_uri_int64(z_name, c"num".as_ptr(), -1);
                let mut keys = Vec::new();
                for k in 0..4 {
                    keys.push(cstr_opt(sqlite3_uri_key(z_name, k)).unwrap_or("None".into()));
                }
                let dbn = cstr_opt(sqlite3_filename_database(z_name)).unwrap_or("None".into());
                let jrn = cstr_opt(sqlite3_filename_journal(z_name)).unwrap_or("None".into());
                let wal = cstr_opt(sqlite3_filename_wal(z_name)).unwrap_or("None".into());
                st.uri_log.push(format!("foo={p_foo},flag={b_flag},num={i_num},keys=[{}],db={dbn},j={jrn},w={wal}", keys.join(",")));
            }
            if flags & SQLITE_OPEN_MAIN_JOURNAL != 0 {
                let dbf = sqlite3_database_file_object(z_name);
                let db_name = if dbf.is_null() {
                    "NULL".to_string()
                } else {
                    st.open_names.get(&(dbf as usize)).cloned().unwrap_or("?".into())
                };
                st.journals.push((s.clone(), db_name));
            }
            s
        };
        st.files.entry(name.clone()).or_default();
        st.open_names.insert(file as usize, name);
        (*file).pMethods = &IO_METHODS;
        if !p_out_flags.is_null() {
            *p_out_flags = flags;
        }
        SQLITE_OK
    })
}

unsafe extern "C" fn vfs_delete(_vfs: *mut sqlite3_vfs, z_name: *const c_char, _sync: c_int) -> c_int {
    let s = CStr::from_ptr(z_name).to_string_lossy().into_owned();
    with_vfs(|st| {
        st.files.remove(&s);
    });
    SQLITE_OK
}

unsafe extern "C" fn vfs_access(_vfs: *mut sqlite3_vfs, z_name: *const c_char, _flags: c_int, p_res: *mut c_int) -> c_int {
    let s = CStr::from_ptr(z_name).to_string_lossy().into_owned();
    with_vfs(|st| {
        *p_res = st.files.contains_key(&s) as c_int;
    });
    SQLITE_OK
}

unsafe extern "C" fn vfs_full_pathname(_vfs: *mut sqlite3_vfs, z_name: *const c_char, n_out: c_int, z_out: *mut c_char) -> c_int {
    let b = CStr::from_ptr(z_name).to_bytes_with_nul();
    if b.len() > n_out as usize {
        return SQLITE_CANTOPEN;
    }
    std::ptr::copy_nonoverlapping(b.as_ptr().cast::<c_char>(), z_out, b.len());
    SQLITE_OK
}

unsafe extern "C" fn vfs_randomness(_vfs: *mut sqlite3_vfs, n: c_int, out: *mut c_char) -> c_int {
    let s = std::slice::from_raw_parts_mut(out.cast::<u8>(), n as usize);
    for (i, b) in s.iter_mut().enumerate() {
        *b = (i * 7 + 3) as u8;
    }
    n
}

unsafe extern "C" fn vfs_sleep(_vfs: *mut sqlite3_vfs, us: c_int) -> c_int {
    us
}

unsafe extern "C" fn vfs_current_time(_vfs: *mut sqlite3_vfs, p: *mut f64) -> c_int {
    *p = 2440587.5 + 1.0e9 / 86400.0;
    SQLITE_OK
}

unsafe extern "C" fn vfs_get_last_error(_vfs: *mut sqlite3_vfs, _n: c_int, _buf: *mut c_char) -> c_int {
    0
}

unsafe fn make_vfs(name: &'static CStr) -> Box<sqlite3_vfs> {
    Box::new(sqlite3_vfs {
        iVersion: 1,
        szOsFile: std::mem::size_of::<MemFile>() as c_int,
        mxPathname: 512,
        pNext: null_mut(),
        zName: name.as_ptr(),
        pAppData: null_mut(),
        xOpen: Some(vfs_open),
        xDelete: Some(vfs_delete),
        xAccess: Some(vfs_access),
        xFullPathname: Some(vfs_full_pathname),
        xDlOpen: None,
        xDlError: None,
        xDlSym: None,
        xDlClose: None,
        xRandomness: Some(vfs_randomness),
        xSleep: Some(vfs_sleep),
        xCurrentTime: Some(vfs_current_time),
        xGetLastError: Some(vfs_get_last_error),
        xCurrentTimeInt64: None,
        xSetSystemCall: None,
        xGetSystemCall: None,
        xNextSystemCall: None,
    })
}

unsafe extern "C" fn auto_ext_a(
    db: *mut sqlite3,
    _pz_err: *mut *mut c_char,
    _p_thunk: *const sqlite3_api_routines,
) -> c_int {
    unsafe extern "C" fn f(ctx: *mut sqlite3_context, _n: c_int, _a: *mut *mut sqlite3_value) {
        sqlite3_result_int(ctx, 111);
    }
    sqlite3_create_function(db, c"auto_fn".as_ptr(), 0, SQLITE_UTF8, null_mut(), Some(f), None, None)
}

unsafe extern "C" fn auto_ext_b(
    db: *mut sqlite3,
    _pz_err: *mut *mut c_char,
    _p_thunk: *const sqlite3_api_routines,
) -> c_int {
    unsafe extern "C" fn f(ctx: *mut sqlite3_context, _n: c_int, _a: *mut *mut sqlite3_value) {
        sqlite3_result_int(ctx, 222);
    }
    sqlite3_create_function(db, c"auto_fn_b".as_ptr(), 0, SQLITE_UTF8, null_mut(), Some(f), None, None)
}

unsafe extern "C" fn auto_ext_err(
    _db: *mut sqlite3,
    pz_err: *mut *mut c_char,
    _p_thunk: *const sqlite3_api_routines,
) -> c_int {
    let msg = b"auto boom\0";
    let p = sqlite3_malloc64(msg.len() as u64).cast::<u8>();
    std::ptr::copy_nonoverlapping(msg.as_ptr(), p, msg.len());
    *pz_err = p.cast();
    SQLITE_ERROR
}

pub fn run(case: &str, dir: &Path) -> Option<String> {
    if !CASES.contains(&case) {
        return None;
    }
    *VFS_STATE.lock().unwrap() = Some(VfsState::default());
    unsafe {
        let out = match case {
            "vfs_register_find_unregister" => {
                let vfs = make_vfs(c"myvfs");
                let vp = Box::into_raw(vfs);
                let orig_dflt = sqlite3_vfs_find(null());
                let f0 = !sqlite3_vfs_find(c"myvfs".as_ptr()).is_null();
                let r1 = sqlite3_vfs_register(vp, 0);
                let f1 = sqlite3_vfs_find(c"myvfs".as_ptr()) == vp;
                let d1 = sqlite3_vfs_find(null()) == orig_dflt;
                let r2 = sqlite3_vfs_register(vp, 1);
                let d2 = sqlite3_vfs_find(null()) == vp;
                let r3 = sqlite3_vfs_unregister(vp);
                let f3 = !sqlite3_vfs_find(c"myvfs".as_ptr()).is_null();
                let d3 = sqlite3_vfs_find(null()) == orig_dflt;
                drop(Box::from_raw(vp));
                format!("{f0},{r1},{f1},{d1},{r2},{d2},{r3},{f3},{d3}")
            }
            "vfs_mem_crud_and_reopen" => {
                let vp = Box::into_raw(make_vfs(c"memqa"));
                assert_eq!(sqlite3_vfs_register(vp, 0), SQLITE_OK);
                let mut db = null_mut();
                assert_eq!(sqlite3_open_v2(c"test.db".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, c"memqa".as_ptr()), SQLITE_OK);
                exec_ok(db, "CREATE TABLE t(a INTEGER PRIMARY KEY, b TEXT)");
                exec_ok(db, "BEGIN; WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 200) INSERT INTO t(b) SELECT printf('%050d', i) FROM n; COMMIT");
                let r1 = fmt_rows(query_strs(db, "SELECT count(*), sum(length(b)) FROM t"));
                sqlite3_close(db);
                let (hdr, open_empty) = with_vfs(|st| (st.files["test.db"][..16].to_vec(), st.open_names.is_empty()));
                let mut db2 = null_mut();
                assert_eq!(sqlite3_open_v2(c"test.db".as_ptr(), &mut db2, SQLITE_OPEN_READONLY, c"memqa".as_ptr()), SQLITE_OK);
                let r2 = fmt_rows(query_strs(db2, "SELECT count(*), sum(length(b)) FROM t"));
                sqlite3_close(db2);
                sqlite3_vfs_unregister(vp);
                drop(Box::from_raw(vp));
                format!("{r1}|{r2}|hdr={}|empty={open_empty}", String::from_utf8_lossy(&hdr[..15]))
            }
            "vfs_short_read_zero_fill" => {
                let vp = Box::into_raw(make_vfs(c"memqa"));
                sqlite3_vfs_register(vp, 0);
                let mut db = null_mut();
                sqlite3_open_v2(c"sr0.db".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, c"memqa".as_ptr());
                exec_ok(db, "PRAGMA page_size=512; CREATE TABLE t(x); INSERT INTO t VALUES (1),(2); VACUUM");
                let r = fmt_rows(query_strs(db, "PRAGMA integrity_check; SELECT sum(x) FROM t"));
                sqlite3_close(db);
                sqlite3_vfs_unregister(vp);
                drop(Box::from_raw(vp));
                r
            }
            "vfs_short_read_partial_page" => {
                let vp = Box::into_raw(make_vfs(c"memqa"));
                sqlite3_vfs_register(vp, 0);
                let mut db = null_mut();
                sqlite3_open_v2(c"srp.db".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, c"memqa".as_ptr());
                exec_ok(db, "PRAGMA page_size=1024; CREATE TABLE t(x); INSERT INTO t VALUES (10), (20)");
                sqlite3_close(db);
                with_vfs(|st| st.partial_read_page2 = true);
                let mut db2 = null_mut();
                sqlite3_open_v2(c"srp.db".as_ptr(), &mut db2, SQLITE_OPEN_READONLY, c"memqa".as_ptr());
                let r = fmt_rows(query_strs(db2, "SELECT sum(x) FROM t"));
                sqlite3_close(db2);
                sqlite3_vfs_unregister(vp);
                drop(Box::from_raw(vp));
                r
            }
            "vfs_error_ioerr_read" => {
                let vp = Box::into_raw(make_vfs(c"memqa"));
                sqlite3_vfs_register(vp, 0);
                let mut db = null_mut();
                sqlite3_open_v2(c"ioe.db".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, c"memqa".as_ptr());
                exec_ok(db, "PRAGMA page_size=1024; CREATE TABLE t(a INTEGER PRIMARY KEY, b TEXT); WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 80) INSERT INTO t(b) SELECT printf('%0200d', i) FROM n");
                sqlite3_close(db);
                with_vfs(|st| st.fail_read_from_off = Some(4096));
                let mut db2 = null_mut();
                sqlite3_open_v2(c"ioe.db".as_ptr(), &mut db2, SQLITE_OPEN_READONLY, c"memqa".as_ptr());
                let e = query_strs(db2, "SELECT count(*) FROM t").unwrap_err();
                sqlite3_close(db2);
                sqlite3_vfs_unregister(vp);
                drop(Box::from_raw(vp));
                e
            }
            "vfs_error_write_and_full" => {
                let vp = Box::into_raw(make_vfs(c"memqa"));
                sqlite3_vfs_register(vp, 0);
                let mut db = null_mut();
                sqlite3_open_v2(c"full.db".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, c"memqa".as_ptr());
                exec_ok(db, "PRAGMA page_size=1024; CREATE TABLE t(b TEXT); INSERT INTO t VALUES ('seed')");
                with_vfs(|st| st.fail_write_from_off = Some((4096, SQLITE_FULL)));
                let e = exec_res(db, "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 100) INSERT INTO t SELECT printf('%0200d', i) FROM n").unwrap_err();
                with_vfs(|st| st.fail_write_from_off = None);
                let r = fmt_rows(query_strs(db, "PRAGMA integrity_check; SELECT count(*) FROM t"));
                sqlite3_close(db);
                sqlite3_vfs_unregister(vp);
                drop(Box::from_raw(vp));
                format!("{e}||{r}")
            }
            "vfs_xfilecontrol_custom_and_fcntl" => {
                let vp = Box::into_raw(make_vfs(c"memqa"));
                sqlite3_vfs_register(vp, 0);
                let mut db = null_mut();
                sqlite3_open_v2(c"fc.db".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, c"memqa".as_ptr());
                exec_ok(db, "CREATE TABLE t(a)");
                let mut q_pw: c_int = -1;
                let rc1 = sqlite3_file_control(db, c"main".as_ptr(), SQLITE_FCNTL_PERSIST_WAL, (&mut q_pw as *mut c_int).cast());
                let mut set_pw: c_int = 1;
                let rc2 = sqlite3_file_control(db, c"main".as_ptr(), SQLITE_FCNTL_PERSIST_WAL, (&mut set_pw as *mut c_int).cast());
                let mut q_pw2: c_int = -1;
                let rc3 = sqlite3_file_control(db, c"main".as_ptr(), SQLITE_FCNTL_PERSIST_WAL, (&mut q_pw2 as *mut c_int).cast());
                let mut cs: c_int = 4096;
                let rc4 = sqlite3_file_control(db, c"main".as_ptr(), SQLITE_FCNTL_CHUNK_SIZE, (&mut cs as *mut c_int).cast());
                let rc5 = sqlite3_file_control(db, c"main".as_ptr(), SQLITE_FCNTL_SYNC, null_mut());
                let (pw_st, cs_st, saw_pw, saw_cs) = with_vfs(|st| {
                    (st.persist_wal, st.chunk_size, st.fctl_ops.contains(&SQLITE_FCNTL_PERSIST_WAL), st.fctl_ops.contains(&SQLITE_FCNTL_CHUNK_SIZE))
                });
                sqlite3_close(db);
                sqlite3_vfs_unregister(vp);
                drop(Box::from_raw(vp));
                format!("{rc1}/{q_pw},{rc2},{rc3}/{q_pw2},{rc4},{rc5}|st={pw_st},{cs_st},{saw_pw},{saw_cs}")
            }
            "vfs_xtruncate_and_vacuum" => {
                let vp = Box::into_raw(make_vfs(c"memqa"));
                sqlite3_vfs_register(vp, 0);
                let mut db = null_mut();
                sqlite3_open_v2(c"tr.db".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, c"memqa".as_ptr());
                exec_ok(db, "PRAGMA auto_vacuum=FULL; CREATE TABLE t(b TEXT); WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 200) INSERT INTO t SELECT printf('%0200d', i) FROM n");
                let sz1 = with_vfs(|st| st.files["tr.db"].len());
                exec_ok(db, "DELETE FROM t; VACUUM");
                let (sz2, tcnt) = with_vfs(|st| (st.files["tr.db"].len(), st.truncates.iter().filter(|(n, _)| n == "tr.db").count()));
                sqlite3_close(db);
                sqlite3_vfs_unregister(vp);
                drop(Box::from_raw(vp));
                format!("shrunk={}:tcnt>0={}", sz2 < sz1, tcnt > 0)
            }
            "vfs_database_file_object" => {
                let vp = Box::into_raw(make_vfs(c"memqa"));
                sqlite3_vfs_register(vp, 0);
                let mut db = null_mut();
                sqlite3_open_v2(c"jrn.db".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, c"memqa".as_ptr());
                exec_ok(db, "CREATE TABLE t(a); INSERT INTO t VALUES (1)");
                sqlite3_close(db);
                sqlite3_vfs_unregister(vp);
                drop(Box::from_raw(vp));
                let j = with_vfs(|st| st.journals.clone());
                format!("nonempty={}:all_match={}", !j.is_empty(), j.iter().all(|(jn, dn)| jn == "jrn.db-journal" && dn == "jrn.db"))
            }
            "vfs_temp_file_open_null_zname" => {
                let vp = Box::into_raw(make_vfs(c"memqa"));
                sqlite3_vfs_register(vp, 0);
                let mut db = null_mut();
                sqlite3_open_v2(c"tmp.db".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, c"memqa".as_ptr());
                exec_ok(db, "PRAGMA temp_store = FILE; CREATE TEMP TABLE tt(x TEXT); WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 300) INSERT INTO tt SELECT printf('%0200d', i) FROM n");
                let r = fmt_rows(query_strs(db, "SELECT count(*) FROM tt"));
                sqlite3_close(db);
                sqlite3_vfs_unregister(vp);
                drop(Box::from_raw(vp));
                let (cnt, del_on_close) = with_vfs(|st| {
                    (st.temp_opens.len(), st.temp_opens.iter().all(|f| f & SQLITE_OPEN_DELETEONCLOSE != 0))
                });
                format!("{r}:temp_opens>0={}:del={del_on_close}", cnt > 0)
            }
            "vfs_uri_open_param_forwarding" => {
                let vp = Box::into_raw(make_vfs(c"memqa"));
                sqlite3_vfs_register(vp, 0);
                let mut db = null_mut();
                sqlite3_open_v2(
                    c"file:uri_test.db?foo=bar&flag=true&num=42".as_ptr(),
                    &mut db,
                    SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_URI,
                    c"memqa".as_ptr(),
                );
                exec_ok(db, "CREATE TABLE t(a)");
                sqlite3_close(db);
                sqlite3_vfs_unregister(vp);
                drop(Box::from_raw(vp));
                with_vfs(|st| st.uri_log.join(";"))
            }
            "vfs_unregister_while_in_use" => {
                let vp = Box::into_raw(make_vfs(c"memqa"));
                sqlite3_vfs_register(vp, 0);
                let mut db = null_mut();
                sqlite3_open_v2(c"unreg.db".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, c"memqa".as_ptr());
                exec_ok(db, "CREATE TABLE t(x); INSERT INTO t VALUES (1)");
                let rc_u = sqlite3_vfs_unregister(vp);
                let found = !sqlite3_vfs_find(c"memqa".as_ptr()).is_null();
                exec_ok(db, "INSERT INTO t VALUES (2)");
                let r = fmt_rows(query_strs(db, "SELECT sum(x) FROM t"));
                sqlite3_close(db);
                drop(Box::from_raw(vp));
                format!("{rc_u},{found}:{r}")
            }
            "db_config_all_bool_flags" => {
                let db = open_mem();
                let ops = [
                    SQLITE_DBCONFIG_ENABLE_FKEY,
                    SQLITE_DBCONFIG_ENABLE_TRIGGER,
                    SQLITE_DBCONFIG_ENABLE_VIEW,
                    SQLITE_DBCONFIG_DEFENSIVE,
                    SQLITE_DBCONFIG_DQS_DML,
                    SQLITE_DBCONFIG_DQS_DDL,
                    SQLITE_DBCONFIG_TRUSTED_SCHEMA,
                    SQLITE_DBCONFIG_REVERSE_SCANORDER,
                    SQLITE_DBCONFIG_ENABLE_QPSG,
                    SQLITE_DBCONFIG_LEGACY_ALTER_TABLE,
                ];
                let mut init = Vec::new();
                for op in ops {
                    let mut cur: c_int = -9;
                    let rc = sqlite3_db_config(db, op, -1 as c_int, &mut cur as *mut c_int);
                    init.push(format!("{op}=({rc},{cur})"));
                }
                // Toggle and verify behavioral effects
                exec_ok(db, "CREATE TABLE p(id INT PRIMARY KEY); CREATE TABLE c(pid INT REFERENCES p(id)); CREATE TABLE log(x); CREATE TRIGGER tr AFTER INSERT ON p BEGIN INSERT INTO log VALUES (NEW.id); END; CREATE VIEW v AS SELECT 42 AS k");
                let mut out_v: c_int = -1;
                sqlite3_db_config(db, SQLITE_DBCONFIG_ENABLE_FKEY, 0 as c_int, &mut out_v as *mut c_int);
                let fk0 = exec_res(db, "INSERT INTO c VALUES (999)").is_ok();
                sqlite3_db_config(db, SQLITE_DBCONFIG_ENABLE_TRIGGER, 0 as c_int, &mut out_v as *mut c_int);
                exec_ok(db, "INSERT INTO p VALUES (1)");
                let tr0 = fmt_rows(query_strs(db, "SELECT count(*) FROM log"));
                sqlite3_db_config(db, SQLITE_DBCONFIG_ENABLE_VIEW, 0 as c_int, &mut out_v as *mut c_int);
                let vw0 = query_strs(db, "SELECT * FROM v").unwrap_err();
                sqlite3_db_config(db, SQLITE_DBCONFIG_DQS_DML, 0 as c_int, &mut out_v as *mut c_int);
                let dqs0 = query_strs(db, "SELECT \"hello\"").unwrap_err();
                sqlite3_db_config(db, SQLITE_DBCONFIG_DEFENSIVE, 1 as c_int, &mut out_v as *mut c_int);
                let def1 = exec_res(db, "PRAGMA writable_schema=ON; DELETE FROM sqlite_schema WHERE 0").unwrap_err();
                sqlite3_db_config(db, SQLITE_DBCONFIG_REVERSE_SCANORDER, 1 as c_int, &mut out_v as *mut c_int);
                exec_ok(db, "CREATE TABLE s(a); INSERT INTO s VALUES (1), (2), (3)");
                let rev = fmt_rows(query_strs(db, "SELECT a FROM s"));
                sqlite3_close(db);
                format!("init=[{}]|fk0={fk0},tr0={tr0},vw0={vw0},dqs0={dqs0},def1={def1},rev={rev}", init.join(","))
            }
            "db_config_maindbname" => {
                let db = open_mem();
                exec_ok(db, "CREATE TABLE t(x); INSERT INTO t VALUES (99)");
                let rc = sqlite3_db_config(db, SQLITE_DBCONFIG_MAINDBNAME, c"custom_main".as_ptr());
                let r1 = fmt_rows(query_strs(db, "SELECT x FROM custom_main.t"));
                let r2 = fmt_rows(query_strs(db, "SELECT seq, name FROM pragma_database_list"));
                sqlite3_close(db);
                format!("{rc}:{r1}:{r2}")
            }
            "db_config_invalid_op" => {
                let db = open_mem();
                let mut cur: c_int = -1;
                let rc = sqlite3_db_config(db, 999999, 0 as c_int, &mut cur as *mut c_int);
                let e = sqlite3_errcode(db);
                let m = cstr_opt(sqlite3_errmsg(db)).unwrap_or_default();
                sqlite3_close(db);
                format!("{rc}:{e}:{m}")
            }
            "txn_state_main_temp_attach" => {
                let db = open_mem();
                exec_ok(db, "CREATE TABLE t(x); CREATE TEMP TABLE tt(x); ATTACH ':memory:' AS aux; CREATE TABLE aux.ta(x)");
                let snap = |db: *mut sqlite3| -> String {
                    let s0 = sqlite3_txn_state(db, null());
                    let sm = sqlite3_txn_state(db, c"main".as_ptr());
                    let st = sqlite3_txn_state(db, c"temp".as_ptr());
                    let sa = sqlite3_txn_state(db, c"aux".as_ptr());
                    let sb = sqlite3_txn_state(db, c"nope".as_ptr());
                    format!("{s0},{sm},{st},{sa},{sb}")
                };
                let t0 = snap(db);
                exec_ok(db, "BEGIN");
                let t1 = snap(db);
                let _ = query_strs(db, "SELECT count(*) FROM t");
                let t2 = snap(db);
                exec_ok(db, "INSERT INTO aux.ta VALUES (1)");
                let t3 = snap(db);
                exec_ok(db, "INSERT INTO t VALUES (2)");
                let t4 = snap(db);
                exec_ok(db, "SAVEPOINT sp1; INSERT INTO tt VALUES (3)");
                let t5 = snap(db);
                exec_ok(db, "ROLLBACK");
                let t6 = snap(db);
                exec_ok(db, "BEGIN IMMEDIATE");
                let t7 = snap(db);
                exec_ok(db, "COMMIT");
                let t8 = snap(db);
                sqlite3_close(db);
                format!("{t0}|{t1}|{t2}|{t3}|{t4}|{t5}|{t6}|{t7}|{t8}")
            }
            "stmt_status_counters" => {
                let db = open_mem();
                exec_ok(db, "CREATE TABLE a(k, v); CREATE TABLE b(k); WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 20) INSERT INTO a SELECT i, i FROM n; INSERT INTO b VALUES (5), (10)");
                let mut st = null_mut();
                sqlite3_prepare_v2(db, c"SELECT a.k FROM a JOIN b ON a.k = b.k ORDER BY a.v DESC".as_ptr(), -1, &mut st, null_mut());
                while sqlite3_step(st) == SQLITE_ROW {}
                let ops = [
                    SQLITE_STMTSTATUS_FULLSCAN_STEP,
                    SQLITE_STMTSTATUS_SORT,
                    SQLITE_STMTSTATUS_AUTOINDEX,
                    SQLITE_STMTSTATUS_VM_STEP,
                    SQLITE_STMTSTATUS_RUN,
                ];
                let mut v1 = Vec::new();
                for op in ops {
                    v1.push(format!("{op}={}", sqlite3_stmt_status(st, op, 0)));
                }
                let mem_pos = sqlite3_stmt_status(st, SQLITE_STMTSTATUS_MEMUSED, 0) > 0;
                // reset
                let mut v2 = Vec::new();
                for op in ops {
                    let before = sqlite3_stmt_status(st, op, 1);
                    let after = sqlite3_stmt_status(st, op, 0);
                    v2.push(format!("{op}={before}->{after}"));
                }
                sqlite3_finalize(st);
                sqlite3_close(db);
                format!("{}|mem>0={mem_pos}|{}", v1.join(","), v2.join(","))
            }
            "stmt_status_reprepare" => {
                let db = open_mem();
                exec_ok(db, "CREATE TABLE t(a INT); INSERT INTO t VALUES (1)");
                let mut st = null_mut();
                sqlite3_prepare_v2(db, c"SELECT a FROM t".as_ptr(), -1, &mut st, null_mut());
                exec_ok(db, "ALTER TABLE t ADD COLUMN b INT DEFAULT 2");
                assert_eq!(sqlite3_step(st), SQLITE_ROW);
                let r1 = sqlite3_stmt_status(st, SQLITE_STMTSTATUS_REPREPARE, 1);
                let r2 = sqlite3_stmt_status(st, SQLITE_STMTSTATUS_REPREPARE, 0);
                sqlite3_finalize(st);
                sqlite3_close(db);
                format!("{r1}->{r2}")
            }
            "db_status_counters" => {
                let db = open_mem();
                exec_ok(db, "CREATE TABLE p(id INT PRIMARY KEY); CREATE TABLE c(pid INT REFERENCES p(id) DEFERRABLE INITIALLY DEFERRED); BEGIN; INSERT INTO c VALUES (99)");
                let (mut cur, mut hi) = (-1, -1);
                let rc_fk = sqlite3_db_status(db, SQLITE_DBSTATUS_DEFERRED_FKS, &mut cur, &mut hi, 0);
                let mut c64: i64 = -1;
                let mut h64: i64 = -1;
                let rc_sch = sqlite3_db_status64(db, SQLITE_DBSTATUS_SCHEMA_USED, &mut c64, &mut h64, 0);
                let sch_pos = c64 > 0 && h64 >= c64;
                let mut c_st: i64 = -1;
                let mut h_st: i64 = -1;
                let rc_cu = sqlite3_db_status64(db, SQLITE_DBSTATUS_CACHE_USED, &mut c_st, &mut h_st, 0);
                let cu_pos = c_st > 0;
                let (mut c_hit, mut h_hit) = (-1, -1);
                let rc_hit = sqlite3_db_status(db, SQLITE_DBSTATUS_CACHE_HIT, &mut c_hit, &mut h_hit, 1);
                let (mut c_bad, mut h_bad) = (-1, -1);
                let rc_bad = sqlite3_db_status(db, -1, &mut c_bad, &mut h_bad, 0);
                exec_ok(db, "ROLLBACK");
                sqlite3_close(db);
                format!("fk=({rc_fk},{cur},{hi}),sch=({rc_sch},{sch_pos}),cu=({rc_cu},{cu_pos}),hit=({rc_hit},{}),bad={rc_bad}", c_hit >= 0)
            }
            "uri_create_filename_and_params" => {
                let params = [
                    c"cache".as_ptr(), c"shared".as_ptr(),
                    c"b1".as_ptr(), c"yes".as_ptr(),
                    c"b0".as_ptr(), c"false".as_ptr(),
                    c"n".as_ptr(), c"-1234567890123".as_ptr(),
                ];
                let f = sqlite3_create_filename(c"/tmp/x.db".as_ptr(), c"/tmp/x.db-journal".as_ptr(), c"/tmp/x.db-wal".as_ptr(), 4, params.as_ptr() as *mut *const c_char);
                let dbn = cstr_opt(sqlite3_filename_database(f)).unwrap_or_default();
                let jrn = cstr_opt(sqlite3_filename_journal(f)).unwrap_or_default();
                let wal = cstr_opt(sqlite3_filename_wal(f)).unwrap_or_default();
                let p_c = cstr_opt(sqlite3_uri_parameter(f, c"cache".as_ptr())).unwrap_or("None".into());
                let p_m = cstr_opt(sqlite3_uri_parameter(f, c"miss".as_ptr())).unwrap_or("None".into());
                let b1 = sqlite3_uri_boolean(f, c"b1".as_ptr(), 0);
                let b0 = sqlite3_uri_boolean(f, c"b0".as_ptr(), 1);
                let bm = sqlite3_uri_boolean(f, c"miss".as_ptr(), 1);
                let n = sqlite3_uri_int64(f, c"n".as_ptr(), 0);
                let nm = sqlite3_uri_int64(f, c"miss".as_ptr(), 99);
                let k0 = cstr_opt(sqlite3_uri_key(f, 0)).unwrap_or("None".into());
                let k3 = cstr_opt(sqlite3_uri_key(f, 3)).unwrap_or("None".into());
                let k4 = cstr_opt(sqlite3_uri_key(f, 4)).unwrap_or("None".into());
                let km = cstr_opt(sqlite3_uri_key(f, -1)).unwrap_or("None".into());
                sqlite3_free_filename(f);
                format!("{dbn}|{jrn}|{wal}|{p_c}|{p_m}|{b1},{b0},{bm}|{n},{nm}|{k0},{k3},{k4},{km}")
            }
            "uri_db_filename" => {
                let db = open_mem();
                let f_mem = sqlite3_db_filename(db, c"main".as_ptr());
                let s_mem = if f_mem.is_null() { "NULL".into() } else { cstr_opt(f_mem).unwrap_or("None".into()) };
                let f_bad = sqlite3_db_filename(db, c"nope".as_ptr());
                let s_bad = if f_bad.is_null() { "NULL".into() } else { cstr_opt(f_bad).unwrap_or("None".into()) };
                let p = dir.join("uri_f.db");
                let uri = CString::new(format!("file:{}?mode=rwc&cache=private", p.display())).unwrap();
                let mut db2 = null_mut();
                sqlite3_open_v2(uri.as_ptr(), &mut db2, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_URI, null());
                let f2 = sqlite3_db_filename(db2, c"main".as_ptr());
                let cp = cstr_opt(sqlite3_uri_parameter(f2, c"cache".as_ptr())).unwrap_or("None".into());
                let mp = cstr_opt(sqlite3_uri_parameter(f2, c"mode".as_ptr())).unwrap_or("None".into());
                let dbn = cstr_opt(sqlite3_filename_database(f2)).unwrap_or("None".into());
                sqlite3_close(db2);
                sqlite3_close(db);
                format!("{s_mem}|{s_bad}|cache={cp},mode={mp},db={dbn}")
            }
            "str_cmp_icmp_nicmp" => {
                let a = [
                    sqlite3_stricmp(c"abc".as_ptr(), c"ABC".as_ptr()),
                    sqlite3_stricmp(c"abc".as_ptr(), c"abd".as_ptr()),
                    sqlite3_stricmp(c"ab".as_ptr(), c"abc".as_ptr()),
                    sqlite3_stricmp(c"".as_ptr(), c"".as_ptr()),
                    sqlite3_stricmp("É".as_ptr().cast(), "é".as_ptr().cast()),
                    sqlite3_strnicmp(c"abc".as_ptr(), c"ABD".as_ptr(), 2),
                    sqlite3_strnicmp(c"abc".as_ptr(), c"ABD".as_ptr(), 3),
                    sqlite3_strnicmp(c"abc".as_ptr(), c"xyz".as_ptr(), 0),
                    sqlite3_strnicmp(c"abc".as_ptr(), c"ABC".as_ptr(), -1),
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
                cases
                    .iter()
                    .map(|(p, s)| {
                        let cp = CString::new(*p).unwrap();
                        let cs = CString::new(*s).unwrap();
                        sqlite3_strglob(cp.as_ptr(), cs.as_ptr()).to_string()
                    })
                    .collect::<Vec<_>>()
                    .join(",")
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
                cases
                    .iter()
                    .map(|(p, s, e)| {
                        let cp = CString::new(*p).unwrap();
                        let cs = CString::new(*s).unwrap();
                        sqlite3_strlike(cp.as_ptr(), cs.as_ptr(), *e).to_string()
                    })
                    .collect::<Vec<_>>()
                    .join(",")
            }
            "keyword_all_and_check" => {
                let n = sqlite3_keyword_count();
                let mut kws = Vec::new();
                for i in 0..n {
                    let mut p: *const c_char = null();
                    let mut len: c_int = 0;
                    let rc = sqlite3_keyword_name(i, &mut p, &mut len);
                    assert_eq!(rc, SQLITE_OK);
                    let s = std::str::from_utf8(std::slice::from_raw_parts(p.cast::<u8>(), len as usize)).unwrap().to_string();
                    kws.push(s);
                }
                let (mut p, mut l) = (null(), 0);
                let rc_neg = sqlite3_keyword_name(-1, &mut p, &mut l);
                let rc_oob = sqlite3_keyword_name(n, &mut p, &mut l);
                let chk = [
                    sqlite3_keyword_check(c"SELECT".as_ptr(), 6),
                    sqlite3_keyword_check(c"select".as_ptr(), 6),
                    sqlite3_keyword_check(c"SELECTX".as_ptr(), 6),
                    sqlite3_keyword_check(c"SELECTX".as_ptr(), 7),
                    sqlite3_keyword_check(c"notkw".as_ptr(), 5),
                    sqlite3_keyword_check(c"".as_ptr(), 0),
                    sqlite3_keyword_check(c"SELECT".as_ptr(), -1),
                ];
                format!("n={n}:has_select={}:neg={rc_neg},oob={rc_oob}:chk={}", kws.iter().any(|k| k == "SELECT"), chk.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))
            }
            "next_stmt_iteration" => {
                let db = open_mem();
                let (mut s1, mut s2, mut s3) = (null_mut(), null_mut(), null_mut());
                sqlite3_prepare_v2(db, c"SELECT 1".as_ptr(), -1, &mut s1, null_mut());
                sqlite3_prepare_v2(db, c"SELECT 2".as_ptr(), -1, &mut s2, null_mut());
                sqlite3_prepare_v2(db, c"SELECT 3".as_ptr(), -1, &mut s3, null_mut());
                let mut l1 = Vec::new();
                let mut cur = sqlite3_next_stmt(db, null_mut());
                while !cur.is_null() {
                    l1.push(cstr_opt(sqlite3_sql(cur)).unwrap_or_default());
                    cur = sqlite3_next_stmt(db, cur);
                }
                sqlite3_finalize(s2);
                let mut l2 = Vec::new();
                let mut cur = sqlite3_next_stmt(db, null_mut());
                while !cur.is_null() {
                    l2.push(cstr_opt(sqlite3_sql(cur)).unwrap_or_default());
                    cur = sqlite3_next_stmt(db, cur);
                }
                sqlite3_finalize(s1);
                sqlite3_finalize(s3);
                let empty = sqlite3_next_stmt(db, null_mut()).is_null();
                sqlite3_close(db);
                format!("[{}]|[{}]|{empty}", l1.join(","), l2.join(","))
            }
            "auto_extension_register_and_cancel" => {
                sqlite3_reset_auto_extension();
                let rc1 = sqlite3_auto_extension(Some(auto_ext_a));
                let db1 = open_mem();
                let r1 = fmt_rows(query_strs(db1, "SELECT auto_fn()"));
                sqlite3_close(db1);
                let c1 = sqlite3_cancel_auto_extension(Some(auto_ext_a));
                let c2 = sqlite3_cancel_auto_extension(Some(auto_ext_a));
                let db2 = open_mem();
                let r2 = query_strs(db2, "SELECT auto_fn()").unwrap_err();
                sqlite3_close(db2);
                sqlite3_reset_auto_extension();
                format!("{rc1}:{r1}|{c1},{c2}|{r2}")
            }
            "auto_extension_error_on_open" => {
                sqlite3_reset_auto_extension();
                sqlite3_auto_extension(Some(auto_ext_err));
                let mut db = null_mut();
                let rc = sqlite3_open(c":memory:".as_ptr(), &mut db);
                let e = db_err(db, rc);
                if !db.is_null() {
                    sqlite3_close(db);
                }
                sqlite3_reset_auto_extension();
                e
            }
            "auto_extension_reset" => {
                sqlite3_reset_auto_extension();
                sqlite3_auto_extension(Some(auto_ext_a));
                sqlite3_auto_extension(Some(auto_ext_b));
                let db1 = open_mem();
                let r1 = fmt_rows(query_strs(db1, "SELECT auto_fn(), auto_fn_b()"));
                sqlite3_close(db1);
                sqlite3_reset_auto_extension();
                let db2 = open_mem();
                let r2 = query_strs(db2, "SELECT auto_fn()").unwrap_err();
                sqlite3_close(db2);
                format!("{r1}|{r2}")
            }
            "control_version" => {
                let v = cstr_opt(sqlite3_libversion()).unwrap_or_default();
                let n = sqlite3_libversion_number();
                let sid = cstr_opt(sqlite3_sourceid()).unwrap_or_default();
                format!("{v}|{n}|{sid}")
            }
            "vfs_deterministic_time_and_random" => {
                let mut vfs = make_vfs(c"memqa");
                sqlite3_vfs_register(&mut *vfs, 1);
                let mut db = null_mut();
                sqlite3_open_v2(c"dt.db".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, c"memqa".as_ptr());
                let r = fmt_rows(query_strs(db, "SELECT unixepoch('now'), datetime('now'), hex(randomblob(8)), random()"));
                sqlite3_close(db);
                sqlite3_vfs_unregister(&mut *vfs);
                r
            }
            "db_config_more_flags_and_reset_db" => {
                let db = open_mem();
                exec_ok(db, "CREATE TABLE t(x); INSERT INTO t VALUES (1); CREATE TRIGGER tr AFTER INSERT ON t BEGIN SELECT 1; END;");
                let mut res = Vec::new();
                for op in [
                    SQLITE_DBCONFIG_ENABLE_QPSG,
                    SQLITE_DBCONFIG_TRIGGER_EQP,
                    SQLITE_DBCONFIG_LEGACY_ALTER_TABLE,
                    SQLITE_DBCONFIG_STMT_SCANSTATUS,
                ] {
                    let mut cur: c_int = -1;
                    let rc1 = sqlite3_db_config(db, op, -1 as c_int, &mut cur as *mut c_int);
                    let mut nxt: c_int = -1;
                    let rc2 = sqlite3_db_config(db, op, if cur == 0 { 1 } else { 0 } as c_int, &mut nxt as *mut c_int);
                    res.push(format!("{op}=({rc1},{cur}->{rc2},{nxt})"));
                }
                let mut ws: c_int = -1;
                let rc_ws = sqlite3_db_config(db, SQLITE_DBCONFIG_WRITABLE_SCHEMA, 1 as c_int, &mut ws as *mut c_int);
                let upd_sm = exec_res(db, "UPDATE sqlite_schema SET name = name WHERE 0");
                let rc_ws0 = sqlite3_db_config(db, SQLITE_DBCONFIG_WRITABLE_SCHEMA, 0 as c_int, &mut ws as *mut c_int);
                let mut rst: c_int = -1;
                let rc_rst = sqlite3_db_config(db, SQLITE_DBCONFIG_RESET_DATABASE, 1 as c_int, &mut rst as *mut c_int);
                exec_ok(db, "VACUUM");
                let _ = sqlite3_db_config(db, SQLITE_DBCONFIG_RESET_DATABASE, 0 as c_int, &mut rst as *mut c_int);
                let after = fmt_rows(query_strs(db, "SELECT count(*) FROM sqlite_schema"));
                sqlite3_close(db);
                format!("{}|ws={rc_ws},{upd_sm:?},{rc_ws0}|rst={rc_rst},{after}", res.join(","))
            }
            "vfs_v2_current_time_int64" => {
                unsafe extern "C" fn vfs_ct64(_vfs: *mut sqlite3_vfs, p: *mut i64) -> c_int {
                    // 2025-01-01 12:34:56.789 UTC in Julian ms: 2460676.5 days + 12h34m56.789s = 212602461296789
                    *p = 212_602_461_296_789;
                    SQLITE_OK
                }
                let mut vfs = make_vfs(c"memqa2");
                vfs.iVersion = 2;
                vfs.xCurrentTimeInt64 = Some(vfs_ct64);
                sqlite3_vfs_register(&mut *vfs, 0);
                let mut db = null_mut();
                sqlite3_open_v2(c"v2.db".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, c"memqa2".as_ptr());
                let r = fmt_rows(query_strs(db, "SELECT datetime('now', 'subsec'), unixepoch('now', 'subsec')"));
                sqlite3_close(db);
                sqlite3_vfs_unregister(&mut *vfs);
                r
            }
            _ => unreachable!(),
        };
        Some(out)
    }
}
