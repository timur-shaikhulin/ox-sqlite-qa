use crate::util::*;
use ox_sqlite::*;
use std::ffi::CString;
use std::path::Path;
use std::sync::{Arc, Mutex};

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

fn fmt_u16_opt(v: Option<Vec<u16>>) -> String {
    match v {
        None => "None".to_string(),
        Some(u) => fmt_u16(&u),
    }
}

fn make_echo_arg(tag: i32) -> Box<dyn Fn(&mut Library, Option<Handle<sqlite3_context>>, &[Handle<sqlite3_value>]) + Send + Sync> {
    Box::new(move |l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]| {
        let mut parts = vec![format!("t={tag},n={}", args.len())];
        for &a in args {
            parts.push(fmt_u16_opt(l.sqlite3_value_text16(a)));
        }
        let s = parts.join(",");
        let u = str_to_u16_ne_bytes(&s);
        l.sqlite3_result_text16(ctx.unwrap(), Some(&u));
    })
}

fn make_cmp(mode: i32) -> Box<dyn Fn(&mut Library, &[u8], &[u8]) -> i32 + Send + Sync> {
    Box::new(move |_l: &mut Library, a: &[u8], b: &[u8]| {
        if mode == 1 {
            log_push(format!("cmp({},{})", a.len(), b.len()));
        } else if mode == 2 {
            return b.cmp(a) as i32;
        }
        a.cmp(b) as i32
    })
}

pub fn run(case: &str, dir: &Path) -> Option<String> {
    if !CASES.contains(&case) {
        return None;
    }
    LOG.lock().unwrap().clear();
    let mut l = Library::new();

    let out = match case {
        "utf16_open16_memory_and_encoding" => {
            let db = l.sqlite3_open16(Some(&str_to_u16_units(":memory:"))).unwrap();
            let r = fmt_rows(query_strs(&mut l, db, "PRAGMA encoding"));
            let _ = l.sqlite3_close(db);
            r
        }
        "utf16_open16_file_and_nonascii" => {
            let p = dir.join("café_日本語.db");
            let u = str_to_u16_units(p.to_str().unwrap());
            let db = l.sqlite3_open16(Some(&u)).unwrap();
            exec_ok(&mut l, db, "CREATE TABLE t(a TEXT); INSERT INTO t VALUES ('ok_é')");
            l.sqlite3_close(db).unwrap();
            let db2 = l.sqlite3_open16(Some(&u)).unwrap();
            let r = fmt_rows(query_strs(&mut l, db2, "SELECT a FROM t"));
            let _ = l.sqlite3_close(db2);
            r
        }
        "utf16_open16_error_and_errmsg16" => {
            let p = dir.join("no_such_dir_xyz/bad.db");
            let u = str_to_u16_units(p.to_str().unwrap());
            let e = l.sqlite3_open16(Some(&u)).map_err(|e| fmt_ox_err(&e)).unwrap_err();
            let db = open_mem(&mut l);
            let rc = match l.sqlite3_prepare_v2(db, Some(b"SELEC 1")) {
                Ok(_) => 0,
                Err(er) => er.code,
            };
            let m16 = fmt_u16_opt(l.sqlite3_errmsg16(db));
            let _ = l.sqlite3_close(db);
            format!("{e}||{rc}:{m16}")
        }
        "utf16_errmsg16_ascii_and_unicode" => {
            let db = open_mem(&mut l);
            let sql = "SELECT * FROM café_表".as_bytes();
            let rc = match l.sqlite3_prepare_v2(db, Some(sql)) {
                Ok(_) => 0,
                Err(er) => er.code,
            };
            let m16 = fmt_u16_opt(l.sqlite3_errmsg16(db));
            let _ = l.sqlite3_close(db);
            format!("{rc}:{m16}")
        }
        "utf16_prepare16_v2_basic_and_tail" => {
            let db = l.sqlite3_open16(Some(&str_to_u16_units(":memory:"))).unwrap();
            let bytes = str_to_u16_ne_bytes("SELECT 1; SELECT 'café';  ");
            let mut rest = &bytes[..];
            let mut parts = Vec::new();
            for _ in 0..4 {
                let (rc, used, val) = match l.sqlite3_prepare16_v2(db, Some(rest)) {
                    Ok((st_opt, tail)) => {
                        let used = rest.len() - tail.len();
                        let val = if let Some(st) = st_opt {
                            let v = match l.sqlite3_step(st) {
                                Ok(Step::Row) => l
                                    .sqlite3_column_text(st, 0)
                                    .map(|c| c.to_string_lossy().into_owned())
                                    .unwrap_or_default(),
                                Ok(Step::Done) => format!("step={SQLITE_DONE}"),
                                Err(e) => format!("step={}", e.code),
                            };
                            let _ = l.sqlite3_finalize(st);
                            v
                        } else {
                            "None".to_string()
                        };
                        (0, used, val)
                    }
                    Err(e) => (e.code, rest.len(), "None".to_string()),
                };
                parts.push(format!("rc={rc},used={used},val={val}"));
                rest = &rest[used..];
                if rest.is_empty() {
                    break;
                }
            }
            let _ = l.sqlite3_close(db);
            parts.join(";")
        }
        "utf16_prepare16_v2_bom_le_be" => {
            let db = open_mem(&mut l);
            let mut le = vec![0xFFu8, 0xFE];
            le.extend("SELECT 'le_é'".encode_utf16().flat_map(u16::to_le_bytes));
            let mut be = vec![0xFEu8, 0xFF];
            be.extend("SELECT 'be_é'".encode_utf16().flat_map(u16::to_be_bytes));
            let mut out = Vec::new();
            for buf in [le, be] {
                let s = match l.sqlite3_prepare16_v2(db, Some(&buf)) {
                    Ok((Some(st), _)) => {
                        let sr = match l.sqlite3_step(st) {
                            Ok(Step::Row) => SQLITE_ROW,
                            Ok(Step::Done) => SQLITE_DONE,
                            Err(e) => e.code,
                        };
                        let txt = l.sqlite3_column_text(st, 0).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
                        let _ = l.sqlite3_finalize(st);
                        format!("{sr}:{txt}")
                    }
                    Ok((None, _)) => "none".to_string(),
                    Err(e) => format!("err:{}", e.code),
                };
                out.push(s);
            }
            let _ = l.sqlite3_close(db);
            out.join("|")
        }
        "utf16_prepare16_v2_embedded_nul" => {
            let db = open_mem(&mut l);
            let bytes = str_to_u16_ne_bytes("SELECT 42\0SELECT 99");
            let (st_opt, tail) = l.sqlite3_prepare16_v2(db, Some(&bytes)).unwrap();
            let used = bytes.len() - tail.len();
            let st = st_opt.unwrap();
            let s = match l.sqlite3_step(st) {
                Ok(Step::Row) => SQLITE_ROW,
                Ok(Step::Done) => SQLITE_DONE,
                Err(e) => e.code,
            };
            let v = l.sqlite3_column_int(st, 0);
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            format!("0:{used}:{s}:{v}")
        }
        "utf16_prepare16_v2_empty_and_err" => {
            let db = open_mem(&mut l);
            let empty: [u8; 0] = [];
            let nul2 = [0u8, 0u8];
            let bad = str_to_u16_ne_bytes("SELEC 1");
            let (rc_empty, s_empty) = match l.sqlite3_prepare16_v2(db, Some(&empty)) {
                Ok((st, _)) => (0, st.is_some()),
                Err(e) => (e.code, false),
            };
            let (rc_nul, s_nul) = match l.sqlite3_prepare16_v2(db, Some(&nul2)) {
                Ok((st, _)) => (0, st.is_some()),
                Err(e) => (e.code, false),
            };
            let (rc_null, s_null) = match l.sqlite3_prepare16_v2(db, None) {
                Ok((st, _)) => (0, st.is_some()),
                Err(e) => (e.code, false),
            };
            let rc_bad = match l.sqlite3_prepare16_v2(db, Some(&bad)) {
                Ok(_) => 0,
                Err(e) => e.code,
            };
            let m = fmt_u16_opt(l.sqlite3_errmsg16(db));
            let _ = l.sqlite3_close(db);
            format!("{rc_empty}/{s_empty};{rc_nul}/{s_nul};{rc_null}/{s_null};{rc_bad}:{m}")
        }
        "utf16_prepare16_v3_flags" => {
            let db = open_mem(&mut l);
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE ft USING fts5(x); CREATE TABLE t(a)");
            let q1 = str_to_u16_ne_bytes("SELECT 1 + 2");
            let (st1, _) = l.sqlite3_prepare16_v3(
                db,
                Some(&q1),
                PrepareFlags::SQLITE_PREPARE_PERSISTENT | PrepareFlags::SQLITE_PREPARE_NORMALIZE,
            ).unwrap();
            let st1 = st1.unwrap();
            let norm = l.sqlite3_normalized_sql(st1).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
            let _ = l.sqlite3_finalize(st1);
            let q2 = str_to_u16_ne_bytes("SELECT * FROM ft");
            let e2 = match l.sqlite3_prepare16_v3(db, Some(&q2), PrepareFlags::SQLITE_PREPARE_NO_VTAB) {
                Ok((Some(s), _)) => {
                    let _ = l.sqlite3_finalize(s);
                    "ok".to_string()
                }
                Ok((None, _)) => "ok".to_string(),
                Err(e) => fmt_ox_err(&e),
            };
            let _ = l.sqlite3_close(db);
            format!("0:{norm}||{e2}")
        }
        "utf16_complete16_cases" => {
            let inputs = ["SELECT 1;", "SELECT 1", "SELECT 'a;", "", "  -- c\n", "CREATE TRIGGER tr AFTER INSERT ON t BEGIN SELECT 1; END;"];
            let mut res = Vec::new();
            for s in inputs {
                let u = str_to_u16_units(s);
                res.push(l.sqlite3_complete16(Some(&u)).to_string());
            }
            res.push(l.sqlite3_complete16(None).to_string());
            res.join(",")
        }
        "utf16_bind_text16_basic_and_bom" => {
            let db = open_mem(&mut l);
            let st = l.sqlite3_prepare_v2(db, Some(b"SELECT typeof(?1), hex(CAST(?1 AS BLOB)), ?1")).unwrap().0.unwrap();
            let native = str_to_u16_ne_bytes("aéb😀");
            let mut le_bom = vec![0xFFu8, 0xFE];
            le_bom.extend("xy".encode_utf16().flat_map(u16::to_le_bytes));
            let mut be_bom = vec![0xFEu8, 0xFF];
            be_bom.extend("zw".encode_utf16().flat_map(u16::to_be_bytes));
            let empty: [u8; 0] = [];
            let mut out = Vec::new();
            for b in [Some(&native[..]), Some(&le_bom[..]), Some(&be_bom[..]), Some(&empty[..]), None] {
                let rc = match l.sqlite3_bind_text16(st, 1, b) {
                    Ok(()) => 0,
                    Err(e) => e.code,
                };
                let step = match l.sqlite3_step(st) {
                    Ok(Step::Row) => SQLITE_ROW,
                    Ok(Step::Done) => SQLITE_DONE,
                    Err(e) => e.code,
                };
                let ty = l.sqlite3_column_text(st, 0).map(|c| c.to_string_lossy().into_owned()).unwrap_or("NULL".into());
                let hx = l.sqlite3_column_text(st, 1).map(|c| c.to_string_lossy().into_owned()).unwrap_or("NULL".into());
                let c16 = fmt_u16_opt(l.sqlite3_column_text16(st, 2));
                let _ = l.sqlite3_reset(st);
                out.push(format!("{rc}/{step}:{ty}:{hx}:{c16}"));
            }
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            out.join(";")
        }
        "utf16_bind_text16_unpaired_surrogate" => {
            let db = open_mem(&mut l);
            let st = l.sqlite3_prepare_v2(db, Some(b"SELECT length(?1), hex(CAST(?1 AS BLOB)), ?1")).unwrap().0.unwrap();
            let bad = u16_to_ne_bytes(&[0xD800, 0x0041, 0xDC00]);
            let rc = match l.sqlite3_bind_text16(st, 1, Some(&bad)) {
                Ok(()) => 0,
                Err(e) => e.code,
            };
            let _ = l.sqlite3_step(st);
            let len = l.sqlite3_column_int(st, 0);
            let hx = l.sqlite3_column_text(st, 1).map(|c| c.to_string_lossy().into_owned()).unwrap_or("NULL".into());
            let c16 = fmt_u16_opt(l.sqlite3_column_text16(st, 2));
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            format!("{rc}:{len}:{hx}:{c16}")
        }
        "utf16_column_text16_and_bytes16" => {
            let db = open_mem(&mut l);
            let st = l.sqlite3_prepare_v2(
                db,
                Some("SELECT NULL, 42, 3.5, '', 'abc', 'héllo', '日本語', '😀', x'41004200'".as_bytes()),
            ).unwrap().0.unwrap();
            assert_eq!(l.sqlite3_step(st), Ok(Step::Row));
            let mut parts = Vec::new();
            for i in 0..9 {
                let t = fmt_u16_opt(l.sqlite3_column_text16(st, i));
                let b = l.sqlite3_column_bytes16(st, i);
                parts.push(format!("{i}=({t},{b})"));
            }
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            parts.join(";")
        }
        "utf16_column_bytes_vs_bytes16_interplay" => {
            let mut res = Vec::new();
            for enc in ["UTF-8", "UTF-16le"] {
                let db = open_mem(&mut l);
                exec_ok(&mut l, db, &format!("PRAGMA encoding = '{enc}'"));
                let st = l.sqlite3_prepare_v2(db, Some("SELECT 'héllo😀', 12345, 'héllo😀', 12345".as_bytes())).unwrap().0.unwrap();
                assert_eq!(l.sqlite3_step(st), Ok(Step::Row));
                for i in [0, 1] {
                    let b16 = l.sqlite3_column_bytes16(st, i);
                    let t8 = l.sqlite3_column_text(st, i).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
                    let b8 = l.sqlite3_column_bytes(st, i);
                    let t16 = fmt_u16_opt(l.sqlite3_column_text16(st, i));
                    res.push(format!("{enc}.{i}:b16={b16},t8={t8},b8={b8},t16={t16}"));
                }
                for i in [2, 3] {
                    let t8 = l.sqlite3_column_text(st, i).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
                    let b16 = l.sqlite3_column_bytes16(st, i);
                    let t16 = fmt_u16_opt(l.sqlite3_column_text16(st, i));
                    let b8 = l.sqlite3_column_bytes(st, i);
                    res.push(format!("{enc}.{i}:t8={t8},b16={b16},t16={t16},b8={b8}"));
                }
                let _ = l.sqlite3_finalize(st);
                let _ = l.sqlite3_close(db);
            }
            res.join(";")
        }
        "utf16_column_bytes16_blob" => {
            let db = open_mem(&mut l);
            let st = l.sqlite3_prepare_v2(db, Some(b"SELECT x'', x'41', x'4142', x'414243'")).unwrap().0.unwrap();
            assert_eq!(l.sqlite3_step(st), Ok(Step::Row));
            let mut out = Vec::new();
            for i in 0..4 {
                out.push(l.sqlite3_column_bytes16(st, i).to_string());
            }
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            out.join(",")
        }
        "utf16_column_name16_and_decltype16" => {
            let db = open_mem(&mut l);
            exec_ok(&mut l, db, "CREATE TABLE t(\"col_é\" \"TYPE_日本語\")");
            let st = l.sqlite3_prepare_v2(db, Some("SELECT \"col_é\", 1+2 AS \"sum_🚀\" FROM t".as_bytes())).unwrap().0.unwrap();
            let mut out = Vec::new();
            for i in 0..2 {
                let n = fmt_u16_opt(l.sqlite3_column_name16(st, i));
                let d = fmt_u16_opt(l.sqlite3_column_decltype16(st, i));
                let dbn = fmt_u16_opt(l.sqlite3_column_database_name16(st, i));
                let tn = fmt_u16_opt(l.sqlite3_column_table_name16(st, i));
                let on = fmt_u16_opt(l.sqlite3_column_origin_name16(st, i));
                out.push(format!("{i}:n={n},d={d},db={dbn},t={tn},o={on}"));
            }
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            out.join(";")
        }
        "utf16_create_function16_scalar" => {
            let db = open_mem(&mut l);
            let name = str_to_u16_units("füñc");
            let rc1 = l.sqlite3_create_function16(
                db,
                Some(&name),
                1,
                FunctionFlags::SQLITE_UTF16 | FunctionFlags::SQLITE_DETERMINISTIC,
                Some(make_echo_arg(1)),
                None,
                None,
            ).map_or_else(|e| e.code, |()| 0);
            let rc2 = l.sqlite3_create_function16(
                db,
                Some(&name),
                -1,
                FunctionFlags::SQLITE_UTF16,
                Some(make_echo_arg(2)),
                None,
                None,
            ).map_or_else(|e| e.code, |()| 0);
            let r = fmt_rows(query_strs(&mut l, db, "SELECT füñc('x'), füñc('a', 'b')"));
            let _ = l.sqlite3_close(db);
            format!("{rc1},{rc2}:{r}")
        }
        "utf16_create_function16_agg_and_overload" => {
            let db = open_mem(&mut l);
            let agg_name = str_to_u16_units("sum16_é");
            let rc1 = l.sqlite3_create_function16(
                db,
                Some(&agg_name),
                1,
                FunctionFlags::SQLITE_UTF16,
                None,
                Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]| {
                    let arg = l.sqlite3_value_int64(args[0]);
                    let s = l.sqlite3_aggregate_context(ctx.unwrap(), 8).unwrap();
                    let v = i64::from_le_bytes(s[..8].try_into().unwrap()) + arg;
                    s[..8].copy_from_slice(&v.to_le_bytes());
                })),
                Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>| {
                    let v = l.sqlite3_aggregate_context(ctx.unwrap(), 8).map_or(0, |s| i64::from_le_bytes(s[..8].try_into().unwrap()));
                    l.sqlite3_result_int64(ctx.unwrap(), v);
                })),
            ).map_or_else(|e| e.code, |()| 0);
            exec_ok(&mut l, db, "CREATE TABLE t(x); INSERT INTO t VALUES (10), (20), (30)");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT sum16_é(x) FROM t"));
            let ov_name = str_to_u16_units("ov16");
            let rc2 = l.sqlite3_create_function16(db, Some(&ov_name), 1, FunctionFlags::SQLITE_UTF16LE, Some(make_echo_arg(10)), None, None).map_or_else(|e| e.code, |()| 0);
            let rc3 = l.sqlite3_create_function16(db, Some(&ov_name), 1, FunctionFlags::SQLITE_UTF16BE, Some(make_echo_arg(20)), None, None).map_or_else(|e| e.code, |()| 0);
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT ov16('hi')"));
            let rc4 = l.sqlite3_create_function16(db, Some(&ov_name), 1, FunctionFlags::SQLITE_UTF16LE, None, None, None).map_or_else(|e| e.code, |()| 0);
            let r3 = fmt_rows(query_strs(&mut l, db, "SELECT ov16('hi')"));
            let rc5 = l.sqlite3_create_function16(db, Some(&ov_name), 1, FunctionFlags::SQLITE_UTF16BE, None, None, None).map_or_else(|e| e.code, |()| 0);
            let r4 = fmt_rows(query_strs(&mut l, db, "SELECT ov16('hi')"));
            let _ = l.sqlite3_close(db);
            format!("{rc1},{rc2},{rc3},{rc4},{rc5}:{r1}|{r2}|{r3}|{r4}")
        }
        "utf16_create_function16_long_name" => {
            let db = open_mem(&mut l);
            let u255 = str_to_u16_units(&"あ".repeat(85));
            let u256 = str_to_u16_units(&"a".repeat(256));
            let rc1 = l.sqlite3_create_function16(db, Some(&u255), 0, FunctionFlags::SQLITE_UTF16, Some(make_echo_arg(1)), None, None).map_or_else(|e| e.code, |()| 0);
            let rc2 = l.sqlite3_create_function16(db, Some(&u256), 0, FunctionFlags::SQLITE_UTF16, Some(make_echo_arg(1)), None, None).map_or_else(|e| e.code, |()| 0);
            let rc3 = l.sqlite3_create_function16(db, None, 0, FunctionFlags::SQLITE_UTF16, Some(make_echo_arg(1)), None, None).map_or_else(|e| e.code, |()| 0);
            let _ = l.sqlite3_close(db);
            format!("{rc1},{rc2},{rc3}")
        }
        "utf16_result_text16_le_be" => {
            let db = open_mem(&mut l);
            let name = str_to_u16_units("res16");
            l.sqlite3_create_function16(
                db,
                Some(&name),
                1,
                FunctionFlags::SQLITE_UTF8,
                Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]| {
                    let ctx = ctx.unwrap();
                    match l.sqlite3_value_int(args[0]) {
                        0 => {
                            let b = str_to_u16_ne_bytes("héllo😀");
                            l.sqlite3_result_text16(ctx, Some(&b));
                        }
                        1 => {
                            let b: Vec<u8> = "abc😀".encode_utf16().flat_map(u16::to_le_bytes).collect();
                            l.sqlite3_result_text16le(ctx, Some(&b));
                        }
                        2 => {
                            let b: Vec<u8> = "abc😀".encode_utf16().flat_map(u16::to_be_bytes).collect();
                            l.sqlite3_result_text16be(ctx, Some(&b));
                        }
                        3 => {
                            let mut b = vec![0xFEu8, 0xFF];
                            b.extend("xy".encode_utf16().flat_map(u16::to_be_bytes));
                            l.sqlite3_result_text16le(ctx, Some(&b));
                        }
                        4 => {
                            let mut b = vec![0xFFu8, 0xFE];
                            b.extend("zw".encode_utf16().flat_map(u16::to_le_bytes));
                            l.sqlite3_result_text16be(ctx, Some(&b));
                        }
                        5 => l.sqlite3_result_text16(ctx, None),
                        6 => l.sqlite3_result_text16(ctx, Some(&[])),
                        7 => {
                            let b: Vec<u8> = "64le😀".encode_utf16().flat_map(u16::to_le_bytes).collect();
                            l.sqlite3_result_text64(ctx, Some(&b), TextEncoding::SQLITE_UTF16LE);
                        }
                        8 => {
                            let b: Vec<u8> = "64be😀".encode_utf16().flat_map(u16::to_be_bytes).collect();
                            l.sqlite3_result_text64(ctx, Some(&b), TextEncoding::SQLITE_UTF16BE);
                        }
                        _ => {
                            // Note: SQLITE_UTF8_ZT requires NUL byte at Z[N]
                            l.sqlite3_result_text64(ctx, Some(b"zt_ok"), TextEncoding::SQLITE_UTF8_ZT);
                        }
                    }
                })),
                None,
                None,
            ).unwrap();
            let mut out = Vec::new();
            for k in 0..10 {
                let q = format!("SELECT typeof(res16({k})), res16({k})");
                let st = l.sqlite3_prepare_v2(db, Some(q.as_bytes())).unwrap().0.unwrap();
                assert_eq!(l.sqlite3_step(st), Ok(Step::Row));
                let ty = l.sqlite3_column_text(st, 0).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
                let v16 = fmt_u16_opt(l.sqlite3_column_text16(st, 1));
                let _ = l.sqlite3_finalize(st);
                out.push(format!("{k}:{ty}:{v16}"));
            }
            let _ = l.sqlite3_close(db);
            out.join(";")
        }
        "utf16_value_text16_le_be_bytes16" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(
                db,
                c"insp16",
                1,
                FunctionFlags::SQLITE_UTF8,
                Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]| {
                    let v = args[0];
                    let enc0 = if l.sqlite3_value_type(v) == Datatype::SQLITE_TEXT {
                        l.sqlite3_value_encoding(v).0.to_string()
                    } else {
                        "nt".to_string()
                    };
                    let b16 = l.sqlite3_value_bytes16(v);
                    let t16 = fmt_u16_opt(l.sqlite3_value_text16(v));
                    let enc1 = if l.sqlite3_value_type(v) == Datatype::SQLITE_TEXT { l.sqlite3_value_encoding(v).0.to_string() } else { "nt".to_string() };
                    let tle = fmt_u16_opt(l.sqlite3_value_text16le(v));
                    let enc2 = if l.sqlite3_value_type(v) == Datatype::SQLITE_TEXT { l.sqlite3_value_encoding(v).0.to_string() } else { "nt".to_string() };
                    let tbe = fmt_u16_opt(l.sqlite3_value_text16be(v));
                    let enc3 = if l.sqlite3_value_type(v) == Datatype::SQLITE_TEXT { l.sqlite3_value_encoding(v).0.to_string() } else { "nt".to_string() };
                    let s = format!("enc={enc0}/{enc1}/{enc2}/{enc3},b16={b16},n={t16},le={tle},be={tbe}");
                    l.sqlite3_result_text(ctx.unwrap(), Some(s.as_bytes()));
                })),
                None,
                None,
            ).unwrap();
            let r = fmt_rows(query_strs(&mut l, db, "SELECT insp16(NULL), insp16(42), insp16(3.5), insp16(''), insp16('héllo😀')"));
            let _ = l.sqlite3_close(db);
            r
        }
        "utf16_value_bytes_vs_bytes16" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(
                db,
                c"vbi",
                2,
                FunctionFlags::SQLITE_UTF8,
                Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]| {
                    let (v0, v1) = (args[0], args[1]);
                    let t_a = l.sqlite3_value_text(v0).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
                    let b16_a = l.sqlite3_value_bytes16(v0);
                    let t16_a = fmt_u16_opt(l.sqlite3_value_text16(v0));
                    let b8_a = l.sqlite3_value_bytes(v0);
                    let t16_b = fmt_u16_opt(l.sqlite3_value_text16(v1));
                    let b8_b = l.sqlite3_value_bytes(v1);
                    let t_b = l.sqlite3_value_text(v1).map(|c| c.to_string_lossy().into_owned()).unwrap_or("None".into());
                    let b16_b = l.sqlite3_value_bytes16(v1);
                    let s = format!("A({t_a},{b16_a},{t16_a},{b8_a})|B({t16_b},{b8_b},{t_b},{b16_b})");
                    l.sqlite3_result_text(ctx.unwrap(), Some(s.as_bytes()));
                })),
                None,
                None,
            ).unwrap();
            let r = fmt_rows(query_strs(&mut l, db, "SELECT vbi('café🚀', 'café🚀'), vbi(987, 987)"));
            let _ = l.sqlite3_close(db);
            r
        }
        "utf16_result_error16" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(
                db,
                c"err16",
                1,
                FunctionFlags::SQLITE_UTF8,
                Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]| {
                    let ctx = ctx.unwrap();
                    match l.sqlite3_value_int(args[0]) {
                        0 => l.sqlite3_result_error16(ctx, Some(&str_to_u16_ne_bytes("err_日本語"))),
                        1 => l.sqlite3_result_error16(ctx, Some(&[])),
                        2 => l.sqlite3_result_error16(ctx, None),
                        3 => {
                            l.sqlite3_result_error16(ctx, Some(&str_to_u16_ne_bytes("with_code")));
                            l.sqlite3_result_error_code(ctx, SQLITE_CONSTRAINT);
                        }
                        _ => {
                            l.sqlite3_result_error_code(ctx, SQLITE_CONSTRAINT);
                            l.sqlite3_result_error16(ctx, Some(&str_to_u16_ne_bytes("reset_code")));
                        }
                    }
                })),
                None,
                None,
            ).unwrap();
            let mut out = Vec::new();
            for k in 0..5 {
                let e = query_strs(&mut l, db, &format!("SELECT err16({k})")).unwrap_err();
                let m16 = fmt_u16_opt(l.sqlite3_errmsg16(db));
                out.push(format!("{k}:{e}:{m16}"));
            }
            let _ = l.sqlite3_close(db);
            out.join(";")
        }
        "utf16_create_collation16_le_be" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_collation16(db, Some(&str_to_u16_units("c_le")), TextEncoding::SQLITE_UTF16LE, Some(make_cmp(1))).unwrap();
            l.sqlite3_create_collation16(db, Some(&str_to_u16_units("c_be")), TextEncoding::SQLITE_UTF16BE, Some(make_cmp(1))).unwrap();
            l.sqlite3_create_collation16(db, Some(&str_to_u16_units("c_nat")), TextEncoding::SQLITE_UTF16, Some(make_cmp(1))).unwrap();
            l.sqlite3_create_collation16(db, Some(&str_to_u16_units("c_aln")), TextEncoding::SQLITE_UTF16_ALIGNED, Some(make_cmp(1))).unwrap();
            exec_ok(&mut l, db, "CREATE TABLE t(s TEXT); INSERT INTO t VALUES ('é'), ('a'), ('😀')");
            let r_le = fmt_rows(query_strs(&mut l, db, "SELECT s FROM t ORDER BY s COLLATE c_le"));
            let r_be = fmt_rows(query_strs(&mut l, db, "SELECT s FROM t ORDER BY s COLLATE c_be"));
            let r_nat = fmt_rows(query_strs(&mut l, db, "SELECT s FROM t ORDER BY s COLLATE c_nat"));
            let r_aln = fmt_rows(query_strs(&mut l, db, "SELECT s FROM t ORDER BY s COLLATE c_aln"));
            let _ = l.sqlite3_close(db);
            format!("le={r_le}|be={r_be}|nat={r_nat}|aln={r_aln}|log={}", log_take())
        }
        "utf16_create_collation16_nul_and_empty" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_collation16(db, Some(&str_to_u16_units("c_nul")), TextEncoding::SQLITE_UTF16LE, Some(make_cmp(1))).unwrap();
            exec_ok(&mut l, db, "CREATE TABLE t(id INT, s TEXT); INSERT INTO t VALUES (1, ''), (2, 'a'), (3, printf('a%cb', 0))");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT id FROM t ORDER BY s COLLATE c_nul, id"));
            let _ = l.sqlite3_close(db);
            format!("{r}|log={}", log_take())
        }
        "utf16_create_collation16_replace_and_drop" => {
            let db = open_mem(&mut l);
            let n = str_to_u16_units("MyColl");
            let rc1 = l.sqlite3_create_collation16(db, Some(&n), TextEncoding::SQLITE_UTF16, Some(make_cmp(0))).map_or_else(|e| e.code, |()| 0);
            exec_ok(&mut l, db, "CREATE TABLE t(s TEXT); INSERT INTO t VALUES ('a'), ('b'), ('c')");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT s FROM t ORDER BY s COLLATE mycoll"));
            let rc2 = l.sqlite3_create_collation(db, c"MYCOLL", TextEncoding::SQLITE_UTF16, Some(make_cmp(2))).map_or_else(|e| e.code, |()| 0);
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT s FROM t ORDER BY s COLLATE MyColl"));
            let rc3 = l.sqlite3_create_collation16(db, Some(&n), TextEncoding::SQLITE_UTF16, None).map_or_else(|e| e.code, |()| 0);
            let r3 = query_strs(&mut l, db, "SELECT s FROM t ORDER BY s COLLATE MyColl").unwrap_err();
            let _ = l.sqlite3_close(db);
            format!("{rc1},{rc2},{rc3}:{r1}|{r2}|{r3}")
        }
        "utf16_collation_needed16" => {
            let db = open_mem(&mut l);
            exec_ok(&mut l, db, "CREATE TABLE t(s TEXT); INSERT INTO t VALUES ('a'), ('b')");
            l.sqlite3_collation_needed16(
                db,
                Some(Box::new(|_l: &mut Library, _db: Option<Handle<sqlite3>>, enc: i32, name: Option<&[u16]>| {
                    log_push(format!("need16(enc={enc},name={})", fmt_u16(name.unwrap_or(&[]))));
                })),
            ).unwrap();
            let r1 = query_strs(&mut l, db, "SELECT s FROM t ORDER BY s COLLATE \"need_é16\"").unwrap_err();
            l.sqlite3_collation_needed16(
                db,
                Some(Box::new(|l: &mut Library, db: Option<Handle<sqlite3>>, enc: i32, name: Option<&[u16]>| {
                    let u = name.unwrap_or(&[]);
                    log_push(format!("need16(enc={enc},name={})", fmt_u16(u)));
                    let _ = l.sqlite3_create_collation16(db.unwrap(), Some(u), TextEncoding::SQLITE_UTF16, Some(make_cmp(2)));
                })),
            ).unwrap();
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT s FROM t ORDER BY s COLLATE \"need_é16\""));
            let _ = l.sqlite3_close(db);
            format!("{r1}|{r2}|log={}", log_take())
        }
        "utf16_db_encoding_mixed" => {
            let db = l.sqlite3_open16(Some(&str_to_u16_units(":memory:"))).unwrap();
            exec_ok(&mut l, db, "PRAGMA encoding = 'UTF-16be'");
            l.sqlite3_create_function16(db, Some(&str_to_u16_units("f_be")), 1, FunctionFlags::SQLITE_UTF16BE, Some(make_echo_arg(1)), None, None).unwrap();
            l.sqlite3_create_collation16(db, Some(&str_to_u16_units("c_mix")), TextEncoding::SQLITE_UTF16BE, Some(make_cmp(2))).unwrap();
            let prep = str_to_u16_ne_bytes("SELECT f_be(?1), ?1 ORDER BY ?1 COLLATE c_mix");
            let st = l.sqlite3_prepare16_v2(db, Some(&prep)).unwrap().0.unwrap();
            let val = str_to_u16_ne_bytes("héllo🚀");
            l.sqlite3_bind_text16(st, 1, Some(&val)).unwrap();
            assert_eq!(l.sqlite3_step(st), Ok(Step::Row));
            let c0 = fmt_u16_opt(l.sqlite3_column_text16(st, 0));
            let c1 = fmt_u16_opt(l.sqlite3_column_text16(st, 1));
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            format!("{c0}|{c1}")
        }
        "utf16_result_text16_bom_only" => {
            let db = open_mem(&mut l);
            l.sqlite3_create_function(
                db,
                c"bom16",
                1,
                FunctionFlags::SQLITE_UTF8,
                Some(Box::new(|l: &mut Library, ctx: Option<Handle<sqlite3_context>>, args: &[Handle<sqlite3_value>]| {
                    let ctx = ctx.unwrap();
                    match l.sqlite3_value_int(args[0]) {
                        0 => l.sqlite3_result_text16(ctx, Some(&[0xFFu8, 0xFE])),
                        1 => l.sqlite3_result_text16le(ctx, Some(&[0xFEu8, 0xFF])),
                        _ => l.sqlite3_result_text16be(ctx, Some(&[0xFFu8, 0xFE])),
                    }
                })),
                None,
                None,
            ).unwrap();
            let st = l.sqlite3_prepare_v2(db, Some(b"SELECT typeof(bom16(0)), length(bom16(0)), length(bom16(1)), length(bom16(2)), length(?1)")).unwrap().0.unwrap();
            l.sqlite3_bind_text16(st, 1, Some(&[0xFFu8, 0xFE])).unwrap();
            assert_eq!(l.sqlite3_step(st), Ok(Step::Row));
            let out = format!(
                "{},{},{},{},{}",
                l.sqlite3_column_text(st, 0).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default(),
                l.sqlite3_column_int(st, 1),
                l.sqlite3_column_int(st, 2),
                l.sqlite3_column_int(st, 3),
                l.sqlite3_column_int(st, 4)
            );
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            out
        }
        "utf16_column_text16_real_and_blob" => {
            let db = open_mem(&mut l);
            let st = l.sqlite3_prepare_v2(db, Some(b"SELECT -0.0, 1e30, 9e999, -9e999, 0.0/0.0, x'0041', x'410042'")).unwrap().0.unwrap();
            assert_eq!(l.sqlite3_step(st), Ok(Step::Row));
            let mut out = Vec::new();
            for i in 0..7 {
                let b = l.sqlite3_column_bytes16(st, i);
                let t = fmt_u16_opt(l.sqlite3_column_text16(st, i));
                out.push(format!("{i}=({b}:{t})"));
            }
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            out.join(";")
        }
        "utf16_collation16_utf8_rep_and_replace" => {
            let db = open_mem(&mut l);
            let n = str_to_u16_units("u8c16");
            let rc1 = l.sqlite3_create_collation16(db, Some(&n), TextEncoding::SQLITE_UTF8, Some(make_cmp(1))).map_or_else(|e| e.code, |()| 0);
            exec_ok(&mut l, db, "CREATE TABLE t(s TEXT); INSERT INTO t VALUES ('b'), ('a'), ('c')");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT s FROM t ORDER BY s COLLATE u8c16"));
            let rc2 = l.sqlite3_create_collation16(db, Some(&n), TextEncoding::SQLITE_UTF8, Some(make_cmp(2))).map_or_else(|e| e.code, |()| 0);
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT s FROM t ORDER BY s COLLATE u8c16"));
            let _ = l.sqlite3_close(db);
            format!("{rc1},{rc2}:{r1}|{r2}|log={}", log_take())
        }
        "utf16_prepare16_v1_and_schema" => {
            let db = open_mem(&mut l);
            exec_ok(&mut l, db, "CREATE TABLE t(x INT)");
            let q = str_to_u16_ne_bytes("SELECT x FROM t; SELECT 99");
            let (st_opt, tail) = l.sqlite3_prepare16(db, Some(&q)).unwrap();
            let st = st_opt.unwrap();
            let tail_off = q.len() - tail.len();
            exec_ok(&mut l, db, "ALTER TABLE t ADD COLUMN y INT");
            let s_rc = match l.sqlite3_step(st) {
                Ok(Step::Row) => SQLITE_ROW,
                Ok(Step::Done) => SQLITE_DONE,
                Err(e) => e.code,
            };
            let f_rc = l.sqlite3_finalize(st).map_or_else(|e| e.code, |()| 0);
            let _ = l.sqlite3_close(db);
            format!("0:tail={tail_off}:step={s_rc}:fin={f_rc}")
        }
        "utf16_bind_text64_encodings" => {
            let db = open_mem(&mut l);
            let st = l.sqlite3_prepare_v2(db, Some(b"SELECT typeof(?1), hex(CAST(?1 AS BLOB)), ?1")).unwrap().0.unwrap();
            let u_le: Vec<u8> = "é😀".encode_utf16().flat_map(u16::to_le_bytes).collect();
            let u_be: Vec<u8> = "é😀".encode_utf16().flat_map(u16::to_be_bytes).collect();
            let u_nat = str_to_u16_ne_bytes("é😀");
            let mut parts = Vec::new();
            for (enc, bytes) in [
                (TextEncoding::SQLITE_UTF16LE, &u_le),
                (TextEncoding::SQLITE_UTF16BE, &u_be),
                (TextEncoding::SQLITE_UTF16, &u_nat),
            ] {
                let rc = l.sqlite3_bind_text64(st, 1, Some(bytes), enc).map_or_else(|e| e.code, |()| 0);
                let _ = l.sqlite3_step(st);
                let ty = l.sqlite3_column_text(st, 0).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
                let hx = l.sqlite3_column_text(st, 1).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
                let c16 = fmt_u16_opt(l.sqlite3_column_text16(st, 2));
                let _ = l.sqlite3_reset(st);
                parts.push(format!("{}:{rc}:{ty}:{hx}:{c16}", enc.0));
            }
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_close(db);
            parts.join(";")
        }
        _ => unreachable!(),
    };
    Some(out)
}
