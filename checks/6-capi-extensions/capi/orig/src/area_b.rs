use crate::c_ext::*;
use crate::util::*;
use libsqlite3_sys::*;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Mutex;

pub const CASES: &[&str] = &[
    "utf16_open16_memory_and_encoding",
    "utf16_open16_file_and_nonascii",
    "utf16_open16_error_and_errmsg16",
    "utf16_errmsg16_ascii_and_unicode",
    "utf16_prepare16_v2_basic_and_tail",
    "utf16_prepare16_v2_bom_le_be",
    "utf16_prepare16_v2_embedded_nul",
    "utf16_prepare16_v2_empty_and_err",
    "utf16_prepare16_v3_flags",
    "utf16_complete16_cases",
    "utf16_bind_text16_basic_and_bom",
    "utf16_bind_text16_unpaired_surrogate",
    "utf16_column_text16_and_bytes16",
    "utf16_column_bytes_vs_bytes16_interplay",
    "utf16_column_bytes16_blob",
    "utf16_column_name16_and_decltype16",
    "utf16_create_function16_scalar",
    "utf16_create_function16_agg_and_overload",
    "utf16_create_function16_long_name",
    "utf16_result_text16_le_be",
    "utf16_value_text16_le_be_bytes16",
    "utf16_value_bytes_vs_bytes16",
    "utf16_result_error16",
    "utf16_create_collation16_le_be",
    "utf16_create_collation16_nul_and_empty",
    "utf16_create_collation16_replace_and_drop",
    "utf16_collation_needed16",
    "utf16_db_encoding_mixed",
    "utf16_result_text16_bom_only",
    "utf16_column_text16_real_and_blob",
    "utf16_collation16_utf8_rep_and_replace",
    "utf16_prepare16_v1_and_schema",
    "utf16_bind_text64_encodings",
];

static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn log_push(s: impl Into<String>) {
    LOG.lock().unwrap().push(s.into());
}
fn log_take() -> String {
    std::mem::take(&mut *LOG.lock().unwrap()).join(";")
}

unsafe fn cstr16_endian(p: *const c_void, be: Option<bool>) -> Option<Vec<u16>> {
    if p.is_null() {
        return None;
    }
    let mut out = Vec::new();
    let mut cur = p.cast::<[u8; 2]>();
    loop {
        let b = std::ptr::read_unaligned(cur);
        let u = match be {
            None => u16::from_ne_bytes(b),
            Some(true) => u16::from_be_bytes(b),
            Some(false) => u16::from_le_bytes(b),
        };
        if u == 0 {
            break;
        }
        out.push(u);
        cur = cur.add(1);
    }
    Some(out)
}

unsafe fn fmt_u16_opt(p: *const c_void) -> String {
    match cstr16_opt(p.cast()) {
        None => "None".to_string(),
        Some(v) => fmt_u16(&v),
    }
}

unsafe fn open16_path(s: &str) -> Result<*mut sqlite3, String> {
    let mut db = null_mut();
    let u = str_to_u16_nul(s);
    let rc = sqlite3_open16(u.as_ptr().cast(), &mut db);
    if rc == SQLITE_OK {
        Ok(db)
    } else {
        let e = db_err(db, rc);
        if !db.is_null() {
            sqlite3_close(db);
        }
        Err(e)
    }
}

unsafe extern "C" fn fn_echo_arg(
    ctx: *mut sqlite3_context,
    n_arg: c_int,
    args: *mut *mut sqlite3_value,
) {
    let tag = sqlite3_user_data(ctx) as usize as i32;
    let mut parts = vec![format!("t={tag},n={n_arg}")];
    for i in 0..n_arg as isize {
        let p = sqlite3_value_text16(*args.offset(i));
        parts.push(fmt_u16_opt(p));
    }
    let s = parts.join(",");
    let u = str_to_u16_ne_bytes(&s);
    sqlite3_result_text16(ctx, u.as_ptr().cast(), u.len() as c_int, SQLITE_TRANSIENT());
}

unsafe extern "C" fn agg_step(
    ctx: *mut sqlite3_context,
    n_arg: c_int,
    args: *mut *mut sqlite3_value,
) {
    let acc = sqlite3_aggregate_context(ctx, 8).cast::<i64>();
    if n_arg > 0 {
        *acc += sqlite3_value_int64(*args);
    }
}

unsafe extern "C" fn agg_final(ctx: *mut sqlite3_context) {
    let acc = sqlite3_aggregate_context(ctx, 8).cast::<i64>();
    let v = if acc.is_null() { 0 } else { *acc };
    sqlite3_result_int64(ctx, v);
}

unsafe extern "C" fn fn_result_variant(
    ctx: *mut sqlite3_context,
    _n_arg: c_int,
    args: *mut *mut sqlite3_value,
) {
    let kind = sqlite3_value_int(*args);
    match kind {
        0 => {
            let b = str_to_u16_ne_bytes("héllo😀");
            sqlite3_result_text16(ctx, b.as_ptr().cast(), b.len() as c_int, SQLITE_TRANSIENT());
        }
        1 => {
            // LE text
            let b: Vec<u8> = "abc😀".encode_utf16().flat_map(u16::to_le_bytes).collect();
            sqlite3_result_text16le(ctx, b.as_ptr().cast(), b.len() as c_int, SQLITE_TRANSIENT());
        }
        2 => {
            // BE text
            let b: Vec<u8> = "abc😀".encode_utf16().flat_map(u16::to_be_bytes).collect();
            sqlite3_result_text16be(ctx, b.as_ptr().cast(), b.len() as c_int, SQLITE_TRANSIENT());
        }
        3 => {
            // result_text16le with BE BOM override (0xFE, 0xFF) followed by BE "xy"
            let mut b = vec![0xFEu8, 0xFF];
            b.extend("xy".encode_utf16().flat_map(u16::to_be_bytes));
            sqlite3_result_text16le(ctx, b.as_ptr().cast(), b.len() as c_int, SQLITE_TRANSIENT());
        }
        4 => {
            // result_text16be with LE BOM override (0xFF, 0xFE) followed by LE "zw"
            let mut b = vec![0xFFu8, 0xFE];
            b.extend("zw".encode_utf16().flat_map(u16::to_le_bytes));
            sqlite3_result_text16be(ctx, b.as_ptr().cast(), b.len() as c_int, SQLITE_TRANSIENT());
        }
        5 => sqlite3_result_text16(ctx, null(), 0, SQLITE_TRANSIENT()),
        6 => {
            let b: [u8; 0] = [];
            sqlite3_result_text16(ctx, b.as_ptr().cast(), 0, SQLITE_TRANSIENT());
        }
        7 => {
            let b: Vec<u8> = "64le😀".encode_utf16().flat_map(u16::to_le_bytes).collect();
            sqlite3_result_text64(ctx, b.as_ptr().cast(), b.len() as u64, SQLITE_TRANSIENT(), SQLITE_UTF16LE as u8);
        }
        8 => {
            let b: Vec<u8> = "64be😀".encode_utf16().flat_map(u16::to_be_bytes).collect();
            sqlite3_result_text64(ctx, b.as_ptr().cast(), b.len() as u64, SQLITE_TRANSIENT(), SQLITE_UTF16BE as u8);
        }
        _ => {
            let b = b"zt_ok\0";
            sqlite3_result_text64(ctx, b.as_ptr().cast(), (b.len() - 1) as u64, SQLITE_TRANSIENT(), SQLITE_UTF8_ZT as u8);
        }
    }
}

unsafe extern "C" fn fn_inspect_val16(
    ctx: *mut sqlite3_context,
    _n_arg: c_int,
    args: *mut *mut sqlite3_value,
) {
    let v = *args;
    let enc0 = if sqlite3_value_type(v) == SQLITE_TEXT {
        sqlite3_value_encoding(v).to_string()
    } else {
        "nt".to_string()
    };
    let b16 = sqlite3_value_bytes16(v);
    let t16 = cstr16_endian(sqlite3_value_text16(v), None).map(|x| fmt_u16(&x)).unwrap_or("None".into());
    let enc1 = if sqlite3_value_type(v) == SQLITE_TEXT { sqlite3_value_encoding(v).to_string() } else { "nt".to_string() };
    let tle = cstr16_endian(sqlite3_value_text16le(v), Some(false)).map(|x| fmt_u16(&x)).unwrap_or("None".into());
    let enc2 = if sqlite3_value_type(v) == SQLITE_TEXT { sqlite3_value_encoding(v).to_string() } else { "nt".to_string() };
    let tbe = cstr16_endian(sqlite3_value_text16be(v), Some(true)).map(|x| fmt_u16(&x)).unwrap_or("None".into());
    let enc3 = if sqlite3_value_type(v) == SQLITE_TEXT { sqlite3_value_encoding(v).to_string() } else { "nt".to_string() };
    let s = format!("enc={enc0}/{enc1}/{enc2}/{enc3},b16={b16},n={t16},le={tle},be={tbe}");
    let cs = CString::new(s).unwrap();
    sqlite3_result_text(ctx, cs.as_ptr(), cs.as_bytes().len() as c_int, SQLITE_TRANSIENT());
}

unsafe extern "C" fn fn_val_bytes_interplay(
    ctx: *mut sqlite3_context,
    _n_arg: c_int,
    args: *mut *mut sqlite3_value,
) {
    let v0 = *args;
    let v1 = *args.offset(1);
    // order A: text -> bytes16 -> text16 -> bytes
    let t_a = cstr_opt(sqlite3_value_text(v0).cast()).unwrap_or("None".into());
    let b16_a = sqlite3_value_bytes16(v0);
    let t16_a = fmt_u16_opt(sqlite3_value_text16(v0));
    let b8_a = sqlite3_value_bytes(v0);
    // order B: text16 -> bytes -> text -> bytes16
    let t16_b = fmt_u16_opt(sqlite3_value_text16(v1));
    let b8_b = sqlite3_value_bytes(v1);
    let t_b = cstr_opt(sqlite3_value_text(v1).cast()).unwrap_or("None".into());
    let b16_b = sqlite3_value_bytes16(v1);
    let s = format!("A({t_a},{b16_a},{t16_a},{b8_a})|B({t16_b},{b8_b},{t_b},{b16_b})");
    let cs = CString::new(s).unwrap();
    sqlite3_result_text(ctx, cs.as_ptr(), cs.as_bytes().len() as c_int, SQLITE_TRANSIENT());
}

unsafe extern "C" fn fn_err16(
    ctx: *mut sqlite3_context,
    _n_arg: c_int,
    args: *mut *mut sqlite3_value,
) {
    match sqlite3_value_int(*args) {
        0 => {
            let b = str_to_u16_ne_bytes("err_日本語");
            sqlite3_result_error16(ctx, b.as_ptr().cast(), b.len() as c_int);
        }
        1 => {
            let b: [u8; 0] = [];
            sqlite3_result_error16(ctx, b.as_ptr().cast(), 0);
        }
        2 => sqlite3_result_error16(ctx, null(), 0),
        3 => {
            let b = str_to_u16_ne_bytes("with_code");
            sqlite3_result_error16(ctx, b.as_ptr().cast(), b.len() as c_int);
            sqlite3_result_error_code(ctx, SQLITE_CONSTRAINT);
        }
        _ => {
            sqlite3_result_error_code(ctx, SQLITE_CONSTRAINT);
            let b = str_to_u16_ne_bytes("reset_code");
            sqlite3_result_error16(ctx, b.as_ptr().cast(), b.len() as c_int);
        }
    }
}

unsafe extern "C" fn cmp_log(
    ud: *mut c_void,
    la: c_int,
    pa: *const c_void,
    lb: c_int,
    pb: *const c_void,
) -> c_int {
    let mode = ud as usize as i32;
    let a = if pa.is_null() || la <= 0 { &[][..] } else { std::slice::from_raw_parts(pa.cast::<u8>(), la as usize) };
    let b = if pb.is_null() || lb <= 0 { &[][..] } else { std::slice::from_raw_parts(pb.cast::<u8>(), lb as usize) };
    if mode == 1 {
        log_push(format!("cmp({},{})", a.len(), b.len()));
    } else if mode == 2 {
        return b.cmp(a) as i32;
    }
    a.cmp(b) as i32
}

unsafe extern "C" fn coll_needed16_cb(
    ud: *mut c_void,
    db: *mut sqlite3,
    enc: c_int,
    z_name: *const c_void,
) {
    let reg = ud as usize as i32;
    let name = cstr16_opt(z_name.cast()).unwrap_or_default();
    log_push(format!("need16(enc={enc},name={})", fmt_u16(&name)));
    if reg != 0 {
        let mut nul = name;
        nul.push(0);
        let _ = sqlite3_create_collation16(db, nul.as_ptr().cast(), SQLITE_UTF16, (2usize) as *mut c_void, Some(cmp_log));
    }
}

pub fn run(case: &str, dir: &Path) -> Option<String> {
    if !CASES.contains(&case) {
        return None;
    }
    LOG.lock().unwrap().clear();
    unsafe {
        let out = match case {
            "utf16_open16_memory_and_encoding" => {
                let db = open16_path(":memory:").unwrap();
                let r = fmt_rows(query_strs(db, "PRAGMA encoding"));
                sqlite3_close(db);
                r
            }
            "utf16_open16_file_and_nonascii" => {
                let p = dir.join("café_日本語.db");
                let ps = p.to_str().unwrap();
                let db = open16_path(ps).unwrap();
                exec_ok(db, "CREATE TABLE t(a TEXT); INSERT INTO t VALUES ('ok_é')");
                sqlite3_close(db);
                let db2 = open16_path(ps).unwrap();
                let r = fmt_rows(query_strs(db2, "SELECT a FROM t"));
                sqlite3_close(db2);
                r
            }
            "utf16_open16_error_and_errmsg16" => {
                let p = dir.join("no_such_dir_xyz/bad.db");
                let e = open16_path(p.to_str().unwrap()).unwrap_err();
                let db = open_mem();
                let mut st = null_mut();
                let rc = sqlite3_prepare_v2(db, c"SELEC 1".as_ptr(), -1, &mut st, null_mut());
                let m16 = fmt_u16_opt(sqlite3_errmsg16(db).cast());
                sqlite3_close(db);
                format!("{e}||{rc}:{m16}")
            }
            "utf16_errmsg16_ascii_and_unicode" => {
                let db = open_mem();
                let mut st = null_mut();
                let sql = CString::new("SELECT * FROM café_表").unwrap();
                let rc = sqlite3_prepare_v2(db, sql.as_ptr(), -1, &mut st, null_mut());
                let m16 = fmt_u16_opt(sqlite3_errmsg16(db).cast());
                sqlite3_close(db);
                format!("{rc}:{m16}")
            }
            "utf16_prepare16_v2_basic_and_tail" => {
                let db = open16_path(":memory:").unwrap();
                let bytes = str_to_u16_ne_bytes("SELECT 1; SELECT 'café';  ");
                let mut rest = &bytes[..];
                let mut parts = Vec::new();
                for _ in 0..4 {
                    let mut st = null_mut();
                    let mut tail: *const c_void = null();
                    let rc = sqlite3_prepare16_v2(db, rest.as_ptr().cast(), rest.len() as c_int, &mut st, &mut tail);
                    let used = if tail.is_null() {
                        rest.len()
                    } else {
                        (tail as usize) - (rest.as_ptr() as usize)
                    };
                    let val = if !st.is_null() {
                        let s = sqlite3_step(st);
                        let v = if s == SQLITE_ROW {
                            cstr_opt(sqlite3_column_text(st, 0).cast()).unwrap_or_default()
                        } else {
                            format!("step={s}")
                        };
                        sqlite3_finalize(st);
                        v
                    } else {
                        "None".to_string()
                    };
                    parts.push(format!("rc={rc},used={used},val={val}"));
                    rest = &rest[used..];
                    if rest.is_empty() {
                        break;
                    }
                }
                sqlite3_close(db);
                parts.join(";")
            }
            "utf16_prepare16_v2_bom_le_be" => {
                let db = open_mem();
                let mut le = vec![0xFFu8, 0xFE];
                le.extend("SELECT 'le_é'".encode_utf16().flat_map(u16::to_le_bytes));
                let mut be = vec![0xFEu8, 0xFF];
                be.extend("SELECT 'be_é'".encode_utf16().flat_map(u16::to_be_bytes));
                let mut out = Vec::new();
                for buf in [le, be] {
                    let mut st = null_mut();
                    let rc = sqlite3_prepare16_v2(db, buf.as_ptr().cast(), buf.len() as c_int, &mut st, null_mut());
                    let s = if rc == SQLITE_OK && !st.is_null() {
                        let sr = sqlite3_step(st);
                        let txt = cstr_opt(sqlite3_column_text(st, 0).cast()).unwrap_or_default();
                        sqlite3_finalize(st);
                        format!("{sr}:{txt}")
                    } else {
                        format!("err:{rc}")
                    };
                    out.push(s);
                }
                sqlite3_close(db);
                out.join("|")
            }
            "utf16_prepare16_v2_embedded_nul" => {
                let db = open_mem();
                let bytes = str_to_u16_ne_bytes("SELECT 42\0SELECT 99");
                let mut st = null_mut();
                let mut tail: *const c_void = null();
                let rc = sqlite3_prepare16_v2(db, bytes.as_ptr().cast(), bytes.len() as c_int, &mut st, &mut tail);
                let used = if tail.is_null() { 999 } else { (tail as usize) - (bytes.as_ptr() as usize) };
                let s = sqlite3_step(st);
                let v = sqlite3_column_int(st, 0);
                sqlite3_finalize(st);
                sqlite3_close(db);
                format!("{rc}:{used}:{s}:{v}")
            }
            "utf16_prepare16_v2_empty_and_err" => {
                let db = open_mem();
                let empty: [u8; 0] = [];
                let nul2 = [0u8, 0u8];
                let bad = str_to_u16_ne_bytes("SELEC 1");
                let mut st = null_mut();
                let rc_empty = sqlite3_prepare16_v2(db, empty.as_ptr().cast(), 0, &mut st, null_mut());
                let s_empty = !st.is_null();
                let rc_nul = sqlite3_prepare16_v2(db, nul2.as_ptr().cast(), 2, &mut st, null_mut());
                let s_nul = !st.is_null();
                let rc_null = sqlite3_prepare16_v2(db, null(), 0, &mut st, null_mut());
                let s_null = !st.is_null();
                let rc_bad = sqlite3_prepare16_v2(db, bad.as_ptr().cast(), bad.len() as c_int, &mut st, null_mut());
                let m = fmt_u16_opt(sqlite3_errmsg16(db).cast());
                sqlite3_close(db);
                format!("{rc_empty}/{s_empty};{rc_nul}/{s_nul};{rc_null}/{s_null};{rc_bad}:{m}")
            }
            "utf16_prepare16_v3_flags" => {
                let db = open_mem();
                exec_ok(db, "CREATE VIRTUAL TABLE ft USING fts5(x); CREATE TABLE t(a)");
                let q1 = str_to_u16_ne_bytes("SELECT 1 + 2");
                let mut st = null_mut();
                let rc1 = sqlite3_prepare16_v3(
                    db,
                    q1.as_ptr().cast(),
                    q1.len() as c_int,
                    SQLITE_PREPARE_PERSISTENT | SQLITE_PREPARE_NORMALIZE,
                    &mut st,
                    null_mut(),
                );
                let norm = cstr_opt(sqlite3_normalized_sql(st)).unwrap_or("None".into());
                sqlite3_finalize(st);
                let q2 = str_to_u16_ne_bytes("SELECT * FROM ft");
                let mut st2 = null_mut();
                let rc2 = sqlite3_prepare16_v3(
                    db,
                    q2.as_ptr().cast(),
                    q2.len() as c_int,
                    SQLITE_PREPARE_NO_VTAB,
                    &mut st2,
                    null_mut(),
                );
                let e2 = if rc2 != SQLITE_OK { db_err(db, rc2) } else { sqlite3_finalize(st2); "ok".into() };
                sqlite3_close(db);
                format!("{rc1}:{norm}||{e2}")
            }
            "utf16_complete16_cases" => {
                let inputs = ["SELECT 1;", "SELECT 1", "SELECT 'a;", "", "  -- c\n", "CREATE TRIGGER tr AFTER INSERT ON t BEGIN SELECT 1; END;"];
                let mut res = Vec::new();
                for s in inputs {
                    let u = str_to_u16_nul(s);
                    res.push(sqlite3_complete16(u.as_ptr().cast()).to_string());
                }
                res.push(sqlite3_complete16(null()).to_string());
                res.join(",")
            }
            "utf16_bind_text16_basic_and_bom" => {
                let db = open_mem();
                let mut st = null_mut();
                sqlite3_prepare_v2(db, c"SELECT typeof(?1), hex(CAST(?1 AS BLOB)), ?1".as_ptr(), -1, &mut st, null_mut());
                let native = str_to_u16_ne_bytes("aéb😀");
                let mut le_bom = vec![0xFFu8, 0xFE];
                le_bom.extend("xy".encode_utf16().flat_map(u16::to_le_bytes));
                let mut be_bom = vec![0xFEu8, 0xFF];
                be_bom.extend("zw".encode_utf16().flat_map(u16::to_be_bytes));
                let empty: [u8; 0] = [];
                let mut out = Vec::new();
                for b in [Some(&native[..]), Some(&le_bom[..]), Some(&be_bom[..]), Some(&empty[..]), None] {
                    let rc = match b {
                        Some(s) => sqlite3_bind_text16(st, 1, s.as_ptr().cast(), s.len() as c_int, SQLITE_TRANSIENT()),
                        None => sqlite3_bind_text16(st, 1, null(), 0, SQLITE_TRANSIENT()),
                    };
                    let step = sqlite3_step(st);
                    let ty = cstr_opt(sqlite3_column_text(st, 0).cast()).unwrap_or("NULL".into());
                    let hx = cstr_opt(sqlite3_column_text(st, 1).cast()).unwrap_or("NULL".into());
                    let c16 = fmt_u16_opt(sqlite3_column_text16(st, 2));
                    sqlite3_reset(st);
                    out.push(format!("{rc}/{step}:{ty}:{hx}:{c16}"));
                }
                sqlite3_finalize(st);
                sqlite3_close(db);
                out.join(";")
            }
            "utf16_bind_text16_unpaired_surrogate" => {
                let db = open_mem();
                let mut st = null_mut();
                sqlite3_prepare_v2(db, c"SELECT length(?1), hex(CAST(?1 AS BLOB)), ?1".as_ptr(), -1, &mut st, null_mut());
                let bad = u16_to_ne_bytes(&[0xD800, 0x0041, 0xDC00]);
                let rc = sqlite3_bind_text16(st, 1, bad.as_ptr().cast(), bad.len() as c_int, SQLITE_TRANSIENT());
                sqlite3_step(st);
                let len = sqlite3_column_int(st, 0);
                let hx = cstr_opt(sqlite3_column_text(st, 1).cast()).unwrap_or("NULL".into());
                let c16 = fmt_u16_opt(sqlite3_column_text16(st, 2));
                sqlite3_finalize(st);
                sqlite3_close(db);
                format!("{rc}:{len}:{hx}:{c16}")
            }
            "utf16_column_text16_and_bytes16" => {
                let db = open_mem();
                let mut st = null_mut();
                sqlite3_prepare_v2(
                    db,
                    c"SELECT NULL, 42, 3.5, '', 'abc', 'héllo', '日本語', '😀', x'41004200'".as_ptr(),
                    -1,
                    &mut st,
                    null_mut(),
                );
                sqlite3_step(st);
                let mut parts = Vec::new();
                for i in 0..9 {
                    let t = fmt_u16_opt(sqlite3_column_text16(st, i));
                    let b = sqlite3_column_bytes16(st, i);
                    parts.push(format!("{i}=({t},{b})"));
                }
                sqlite3_finalize(st);
                sqlite3_close(db);
                parts.join(";")
            }
            "utf16_column_bytes_vs_bytes16_interplay" => {
                let mut res = Vec::new();
                for enc in ["UTF-8", "UTF-16le"] {
                    let db = open_mem();
                    exec_ok(db, &format!("PRAGMA encoding = '{enc}'"));
                    let mut st = null_mut();
                    sqlite3_prepare_v2(db, c"SELECT 'héllo😀', 12345, 'héllo😀', 12345".as_ptr(), -1, &mut st, null_mut());
                    sqlite3_step(st);
                    // col 0 & 1: bytes16 -> text -> bytes -> text16
                    for i in [0, 1] {
                        let b16 = sqlite3_column_bytes16(st, i);
                        let t8 = cstr_opt(sqlite3_column_text(st, i).cast()).unwrap_or_default();
                        let b8 = sqlite3_column_bytes(st, i);
                        let t16 = fmt_u16_opt(sqlite3_column_text16(st, i));
                        res.push(format!("{enc}.{i}:b16={b16},t8={t8},b8={b8},t16={t16}"));
                    }
                    // col 2 & 3: text -> bytes16 -> text16 -> bytes
                    for i in [2, 3] {
                        let t8 = cstr_opt(sqlite3_column_text(st, i).cast()).unwrap_or_default();
                        let b16 = sqlite3_column_bytes16(st, i);
                        let t16 = fmt_u16_opt(sqlite3_column_text16(st, i));
                        let b8 = sqlite3_column_bytes(st, i);
                        res.push(format!("{enc}.{i}:t8={t8},b16={b16},t16={t16},b8={b8}"));
                    }
                    sqlite3_finalize(st);
                    sqlite3_close(db);
                }
                res.join(";")
            }
            "utf16_column_bytes16_blob" => {
                let db = open_mem();
                let mut st = null_mut();
                sqlite3_prepare_v2(db, c"SELECT x'', x'41', x'4142', x'414243'".as_ptr(), -1, &mut st, null_mut());
                sqlite3_step(st);
                let mut out = Vec::new();
                for i in 0..4 {
                    out.push(sqlite3_column_bytes16(st, i).to_string());
                }
                sqlite3_finalize(st);
                sqlite3_close(db);
                out.join(",")
            }
            "utf16_column_name16_and_decltype16" => {
                let db = open_mem();
                exec_ok(db, "CREATE TABLE t(\"col_é\" \"TYPE_日本語\")");
                let mut st = null_mut();
                let sql = CString::new("SELECT \"col_é\", 1+2 AS \"sum_🚀\" FROM t").unwrap();
                sqlite3_prepare_v2(db, sql.as_ptr(), -1, &mut st, null_mut());
                let mut out = Vec::new();
                for i in 0..2 {
                    let n = fmt_u16_opt(sqlite3_column_name16(st, i));
                    let d = fmt_u16_opt(sqlite3_column_decltype16(st, i));
                    let dbn = fmt_u16_opt(sqlite3_column_database_name16(st, i));
                    let tn = fmt_u16_opt(sqlite3_column_table_name16(st, i));
                    let on = fmt_u16_opt(sqlite3_column_origin_name16(st, i));
                    out.push(format!("{i}:n={n},d={d},db={dbn},t={tn},o={on}"));
                }
                sqlite3_finalize(st);
                sqlite3_close(db);
                out.join(";")
            }
            "utf16_create_function16_scalar" => {
                let db = open_mem();
                let name = str_to_u16_nul("füñc");
                let rc1 = sqlite3_create_function16(db, name.as_ptr().cast(), 1, SQLITE_UTF16 | SQLITE_DETERMINISTIC, (1usize) as *mut c_void, Some(fn_echo_arg), None, None);
                let rc2 = sqlite3_create_function16(db, name.as_ptr().cast(), -1, SQLITE_UTF16, (2usize) as *mut c_void, Some(fn_echo_arg), None, None);
                let r = fmt_rows(query_strs(db, "SELECT füñc('x'), füñc('a', 'b')"));
                sqlite3_close(db);
                format!("{rc1},{rc2}:{r}")
            }
            "utf16_create_function16_agg_and_overload" => {
                let db = open_mem();
                let agg_name = str_to_u16_nul("sum16_é");
                let rc1 = sqlite3_create_function16(db, agg_name.as_ptr().cast(), 1, SQLITE_UTF16, null_mut(), None, Some(agg_step), Some(agg_final));
                exec_ok(db, "CREATE TABLE t(x); INSERT INTO t VALUES (10), (20), (30)");
                let r1 = fmt_rows(query_strs(db, "SELECT sum16_é(x) FROM t"));
                let ov_name = str_to_u16_nul("ov16");
                let rc2 = sqlite3_create_function16(db, ov_name.as_ptr().cast(), 1, SQLITE_UTF16LE, (10usize) as *mut c_void, Some(fn_echo_arg), None, None);
                let rc3 = sqlite3_create_function16(db, ov_name.as_ptr().cast(), 1, SQLITE_UTF16BE, (20usize) as *mut c_void, Some(fn_echo_arg), None, None);
                let r2 = fmt_rows(query_strs(db, "SELECT ov16('hi')"));
                let rc4 = sqlite3_create_function16(db, ov_name.as_ptr().cast(), 1, SQLITE_UTF16LE, null_mut(), None, None, None);
                let r3 = fmt_rows(query_strs(db, "SELECT ov16('hi')"));
                let rc5 = sqlite3_create_function16(db, ov_name.as_ptr().cast(), 1, SQLITE_UTF16BE, null_mut(), None, None, None);
                let r4 = fmt_rows(query_strs(db, "SELECT ov16('hi')"));
                sqlite3_close(db);
                format!("{rc1},{rc2},{rc3},{rc4},{rc5}:{r1}|{r2}|{r3}|{r4}")
            }
            "utf16_create_function16_long_name" => {
                let db = open_mem();
                let n255: String = "あ".repeat(85); // 255 UTF-8 bytes
                let n256: String = "a".repeat(256);
                let u255 = str_to_u16_nul(&n255);
                let u256 = str_to_u16_nul(&n256);
                let rc1 = sqlite3_create_function16(db, u255.as_ptr().cast(), 0, SQLITE_UTF16, null_mut(), Some(fn_echo_arg), None, None);
                let rc2 = sqlite3_create_function16(db, u256.as_ptr().cast(), 0, SQLITE_UTF16, null_mut(), Some(fn_echo_arg), None, None);
                let rc3 = sqlite3_create_function16(db, null(), 0, SQLITE_UTF16, null_mut(), Some(fn_echo_arg), None, None);
                sqlite3_close(db);
                format!("{rc1},{rc2},{rc3}")
            }
            "utf16_result_text16_le_be" => {
                let db = open_mem();
                let name = str_to_u16_nul("res16");
                sqlite3_create_function16(db, name.as_ptr().cast(), 1, SQLITE_UTF8, null_mut(), Some(fn_result_variant), None, None);
                let mut out = Vec::new();
                for k in 0..10 {
                    let mut st = null_mut();
                    let q = CString::new(format!("SELECT typeof(res16({k})), res16({k})")).unwrap();
                    sqlite3_prepare_v2(db, q.as_ptr(), -1, &mut st, null_mut());
                    sqlite3_step(st);
                    let ty = cstr_opt(sqlite3_column_text(st, 0).cast()).unwrap_or_default();
                    let v16 = fmt_u16_opt(sqlite3_column_text16(st, 1));
                    sqlite3_finalize(st);
                    out.push(format!("{k}:{ty}:{v16}"));
                }
                sqlite3_close(db);
                out.join(";")
            }
            "utf16_value_text16_le_be_bytes16" => {
                let db = open_mem();
                sqlite3_create_function(db, c"insp16".as_ptr(), 1, SQLITE_UTF8, null_mut(), Some(fn_inspect_val16), None, None);
                let r = fmt_rows(query_strs(
                    db,
                    "SELECT insp16(NULL), insp16(42), insp16(3.5), insp16(''), insp16('héllo😀')",
                ));
                sqlite3_close(db);
                r
            }
            "utf16_value_bytes_vs_bytes16" => {
                let db = open_mem();
                sqlite3_create_function(db, c"vbi".as_ptr(), 2, SQLITE_UTF8, null_mut(), Some(fn_val_bytes_interplay), None, None);
                let r = fmt_rows(query_strs(db, "SELECT vbi('café🚀', 'café🚀'), vbi(987, 987)"));
                sqlite3_close(db);
                r
            }
            "utf16_result_error16" => {
                let db = open_mem();
                sqlite3_create_function(db, c"err16".as_ptr(), 1, SQLITE_UTF8, null_mut(), Some(fn_err16), None, None);
                let mut out = Vec::new();
                for k in 0..5 {
                    let e = query_strs(db, &format!("SELECT err16({k})")).unwrap_err();
                    let m16 = fmt_u16_opt(sqlite3_errmsg16(db).cast());
                    out.push(format!("{k}:{e}:{m16}"));
                }
                sqlite3_close(db);
                out.join(";")
            }
            "utf16_create_collation16_le_be" => {
                let db = open_mem();
                let n_le = str_to_u16_nul("c_le");
                let n_be = str_to_u16_nul("c_be");
                let n_nat = str_to_u16_nul("c_nat");
                let n_aln = str_to_u16_nul("c_aln");
                sqlite3_create_collation16(db, n_le.as_ptr().cast(), SQLITE_UTF16LE, (1usize) as *mut c_void, Some(cmp_log));
                sqlite3_create_collation16(db, n_be.as_ptr().cast(), SQLITE_UTF16BE, (1usize) as *mut c_void, Some(cmp_log));
                sqlite3_create_collation16(db, n_nat.as_ptr().cast(), SQLITE_UTF16, (1usize) as *mut c_void, Some(cmp_log));
                sqlite3_create_collation16(db, n_aln.as_ptr().cast(), SQLITE_UTF16_ALIGNED, (1usize) as *mut c_void, Some(cmp_log));
                exec_ok(db, "CREATE TABLE t(s TEXT); INSERT INTO t VALUES ('é'), ('a'), ('😀')");
                let r_le = fmt_rows(query_strs(db, "SELECT s FROM t ORDER BY s COLLATE c_le"));
                let r_be = fmt_rows(query_strs(db, "SELECT s FROM t ORDER BY s COLLATE c_be"));
                let r_nat = fmt_rows(query_strs(db, "SELECT s FROM t ORDER BY s COLLATE c_nat"));
                let r_aln = fmt_rows(query_strs(db, "SELECT s FROM t ORDER BY s COLLATE c_aln"));
                sqlite3_close(db);
                format!("le={r_le}|be={r_be}|nat={r_nat}|aln={r_aln}|log={}", log_take())
            }
            "utf16_create_collation16_nul_and_empty" => {
                let db = open_mem();
                let n = str_to_u16_nul("c_nul");
                sqlite3_create_collation16(db, n.as_ptr().cast(), SQLITE_UTF16LE, (1usize) as *mut c_void, Some(cmp_log));
                exec_ok(db, "CREATE TABLE t(id INT, s TEXT); INSERT INTO t VALUES (1, ''), (2, 'a'), (3, printf('a%cb', 0))");
                let r = fmt_rows(query_strs(db, "SELECT id FROM t ORDER BY s COLLATE c_nul, id"));
                sqlite3_close(db);
                format!("{r}|log={}", log_take())
            }
            "utf16_create_collation16_replace_and_drop" => {
                let db = open_mem();
                let n = str_to_u16_nul("MyColl");
                let rc1 = sqlite3_create_collation16(db, n.as_ptr().cast(), SQLITE_UTF16, (0usize) as *mut c_void, Some(cmp_log));
                exec_ok(db, "CREATE TABLE t(s TEXT); INSERT INTO t VALUES ('a'), ('b'), ('c')");
                let r1 = fmt_rows(query_strs(db, "SELECT s FROM t ORDER BY s COLLATE mycoll"));
                let rc2 = sqlite3_create_collation(db, c"MYCOLL".as_ptr(), SQLITE_UTF16, (2usize) as *mut c_void, Some(cmp_log));
                let r2 = fmt_rows(query_strs(db, "SELECT s FROM t ORDER BY s COLLATE MyColl"));
                let rc3 = sqlite3_create_collation16(db, n.as_ptr().cast(), SQLITE_UTF16, null_mut(), None);
                let r3 = query_strs(db, "SELECT s FROM t ORDER BY s COLLATE MyColl").unwrap_err();
                sqlite3_close(db);
                format!("{rc1},{rc2},{rc3}:{r1}|{r2}|{r3}")
            }
            "utf16_collation_needed16" => {
                let db = open_mem();
                exec_ok(db, "CREATE TABLE t(s TEXT); INSERT INTO t VALUES ('a'), ('b')");
                sqlite3_collation_needed16(db, (0usize) as *mut c_void, Some(coll_needed16_cb));
                let r1 = query_strs(db, "SELECT s FROM t ORDER BY s COLLATE \"need_é16\"").unwrap_err();
                sqlite3_collation_needed16(db, (1usize) as *mut c_void, Some(coll_needed16_cb));
                let r2 = fmt_rows(query_strs(db, "SELECT s FROM t ORDER BY s COLLATE \"need_é16\""));
                sqlite3_close(db);
                format!("{r1}|{r2}|log={}", log_take())
            }
            "utf16_db_encoding_mixed" => {
                let db = open16_path(":memory:").unwrap();
                exec_ok(db, "PRAGMA encoding = 'UTF-16be'");
                let fn_name = str_to_u16_nul("f_be");
                let coll_name = str_to_u16_nul("c_mix");
                sqlite3_create_function16(db, fn_name.as_ptr().cast(), 1, SQLITE_UTF16BE, (1usize) as *mut c_void, Some(fn_echo_arg), None, None);
                sqlite3_create_collation16(db, coll_name.as_ptr().cast(), SQLITE_UTF16BE, (2usize) as *mut c_void, Some(cmp_log));
                let prep = str_to_u16_ne_bytes("SELECT f_be(?1), ?1 ORDER BY ?1 COLLATE c_mix");
                let mut st = null_mut();
                sqlite3_prepare16_v2(db, prep.as_ptr().cast(), prep.len() as c_int, &mut st, null_mut());
                let val = str_to_u16_ne_bytes("héllo🚀");
                sqlite3_bind_text16(st, 1, val.as_ptr().cast(), val.len() as c_int, SQLITE_TRANSIENT());
                sqlite3_step(st);
                let c0 = fmt_u16_opt(sqlite3_column_text16(st, 0));
                let c1 = fmt_u16_opt(sqlite3_column_text16(st, 1));
                sqlite3_finalize(st);
                sqlite3_close(db);
                format!("{c0}|{c1}")
            }
            "utf16_result_text16_bom_only" => {
                unsafe extern "C" fn fn_bom(ctx: *mut sqlite3_context, _n: c_int, args: *mut *mut sqlite3_value) {
                    match sqlite3_value_int(*args) {
                        0 => sqlite3_result_text16(ctx, [0xFFu8, 0xFE].as_ptr().cast(), 2, SQLITE_TRANSIENT()),
                        1 => sqlite3_result_text16le(ctx, [0xFEu8, 0xFF].as_ptr().cast(), 2, SQLITE_TRANSIENT()),
                        _ => sqlite3_result_text16be(ctx, [0xFFu8, 0xFE].as_ptr().cast(), 2, SQLITE_TRANSIENT()),
                    }
                }
                let db = open_mem();
                sqlite3_create_function(db, c"bom16".as_ptr(), 1, SQLITE_UTF8, null_mut(), Some(fn_bom), None, None);
                let mut st = null_mut();
                sqlite3_prepare_v2(db, c"SELECT typeof(bom16(0)), length(bom16(0)), length(bom16(1)), length(bom16(2)), length(?1)".as_ptr(), -1, &mut st, null_mut());
                sqlite3_bind_text16(st, 1, [0xFFu8, 0xFE].as_ptr().cast(), 2, SQLITE_TRANSIENT());
                sqlite3_step(st);
                let out = format!(
                    "{},{},{},{},{}",
                    cstr_opt(sqlite3_column_text(st, 0).cast()).unwrap_or_default(),
                    sqlite3_column_int(st, 1),
                    sqlite3_column_int(st, 2),
                    sqlite3_column_int(st, 3),
                    sqlite3_column_int(st, 4)
                );
                sqlite3_finalize(st);
                sqlite3_close(db);
                out
            }
            "utf16_column_text16_real_and_blob" => {
                let db = open_mem();
                let mut st = null_mut();
                sqlite3_prepare_v2(db, c"SELECT -0.0, 1e30, 9e999, -9e999, 0.0/0.0, x'0041', x'410042'".as_ptr(), -1, &mut st, null_mut());
                sqlite3_step(st);
                let mut out = Vec::new();
                for i in 0..7 {
                    let b = sqlite3_column_bytes16(st, i);
                    let t = fmt_u16_opt(sqlite3_column_text16(st, i));
                    out.push(format!("{i}=({b}:{t})"));
                }
                sqlite3_finalize(st);
                sqlite3_close(db);
                out.join(";")
            }
            "utf16_collation16_utf8_rep_and_replace" => {
                let db = open_mem();
                let n = str_to_u16_nul("u8c16");
                let rc1 = sqlite3_create_collation16(db, n.as_ptr().cast(), SQLITE_UTF8, (1usize) as *mut c_void, Some(cmp_log));
                exec_ok(db, "CREATE TABLE t(s TEXT); INSERT INTO t VALUES ('b'), ('a'), ('c')");
                let r1 = fmt_rows(query_strs(db, "SELECT s FROM t ORDER BY s COLLATE u8c16"));
                let rc2 = sqlite3_create_collation16(db, n.as_ptr().cast(), SQLITE_UTF8, (2usize) as *mut c_void, Some(cmp_log));
                let r2 = fmt_rows(query_strs(db, "SELECT s FROM t ORDER BY s COLLATE u8c16"));
                sqlite3_close(db);
                format!("{rc1},{rc2}:{r1}|{r2}|log={}", log_take())
            }
            "utf16_prepare16_v1_and_schema" => {
                let db = open_mem();
                exec_ok(db, "CREATE TABLE t(x INT)");
                let q = str_to_u16_ne_bytes("SELECT x FROM t; SELECT 99");
                let mut st = null_mut();
                let mut tail: *const c_void = null();
                let rc1 = sqlite3_prepare16(db, q.as_ptr().cast(), q.len() as c_int, &mut st, &mut tail);
                let tail_off = if tail.is_null() { -1 } else { (tail as usize - q.as_ptr() as usize) as isize };
                exec_ok(db, "ALTER TABLE t ADD COLUMN y INT");
                let s_rc = sqlite3_step(st);
                let f_rc = sqlite3_finalize(st);
                sqlite3_close(db);
                format!("{rc1}:tail={tail_off}:step={s_rc}:fin={f_rc}")
            }
            "utf16_bind_text64_encodings" => {
                let db = open_mem();
                let mut st = null_mut();
                sqlite3_prepare_v2(db, c"SELECT typeof(?1), hex(CAST(?1 AS BLOB)), ?1".as_ptr(), -1, &mut st, null_mut());
                let u_le: Vec<u8> = "é😀".encode_utf16().flat_map(u16::to_le_bytes).collect();
                let u_be: Vec<u8> = "é😀".encode_utf16().flat_map(u16::to_be_bytes).collect();
                let u_nat = str_to_u16_ne_bytes("é😀");
                let mut parts = Vec::new();
                for (enc, bytes) in [(SQLITE_UTF16LE, &u_le), (SQLITE_UTF16BE, &u_be), (SQLITE_UTF16, &u_nat)] {
                    let rc = sqlite3_bind_text64(st, 1, bytes.as_ptr().cast(), bytes.len() as u64, SQLITE_TRANSIENT(), enc as u8);
                    sqlite3_step(st);
                    let ty = cstr_opt(sqlite3_column_text(st, 0).cast()).unwrap_or_default();
                    let hx = cstr_opt(sqlite3_column_text(st, 1).cast()).unwrap_or_default();
                    let c16 = fmt_u16_opt(sqlite3_column_text16(st, 2));
                    sqlite3_reset(st);
                    parts.push(format!("{enc}:{rc}:{ty}:{hx}:{c16}"));
                }
                sqlite3_finalize(st);
                sqlite3_close(db);
                parts.join(";")
            }
            _ => unreachable!(),
        };
        Some(out)
    }
}
