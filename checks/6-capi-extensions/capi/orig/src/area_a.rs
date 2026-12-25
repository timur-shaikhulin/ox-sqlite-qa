use crate::c_ext::*;
use crate::util::*;
use libsqlite3_sys::*;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use std::sync::Mutex;

pub const CASES: &[&str] = &[
    "fts5_tok_doc_query_prefix_aux",
    "fts5_tok_colocated",
    "fts5_tok_multi_expansion",
    "fts5_tok_empty_input",
    "fts5_tok_utf8_offsets",
    "fts5_tok_args",
    "fts5_tok_xcreate_error",
    "fts5_tok_xtokenize_error",
    "fts5_tok_xdelete_count",
    "fts5_tok_v2_basic",
    "fts5_tok_v2_bad_version",
    "fts5_tok_replace_overwrite",
    "fts5_tok_find_builtin",
    "fts5_aux_user_data",
    "fts5_aux_column_and_row_count",
    "fts5_aux_column_total_size",
    "fts5_aux_column_text_and_size",
    "fts5_aux_phrase_count_and_size",
    "fts5_aux_inst_count_and_inst",
    "fts5_aux_rowid",
    "fts5_aux_xtok_inside_aux",
    "fts5_aux_query_token_and_inst_token",
    "fts5_aux_column_locale",
    "fts5_aux_xtokenize_v2",
    "fts5_aux_auxdata_overwrite",
    "fts5_aux_phrase_first_hit",
    "fts5_aux_phrase_first_col_hit",
    "fts5_aux_query_phrase_multi",
    "fts5_aux_query_phrase_nested",
    "fts5_aux_non_fts5_match_error",
    "fts5_aux_contentless",
    "fts5_aux_order_by_rank",
    "fts5_aux_xquery_phrase_abort_err",
    "fts5_tok_colocated_offset_and_prefix",
    "fts5_tok_find_v1_v2_cross",
];

static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
static COUNT_CREATE: AtomicI32 = AtomicI32::new(0);
static COUNT_DELETE: AtomicI32 = AtomicI32::new(0);
static AUX_DROPS: AtomicI32 = AtomicI32::new(0);

fn log_push(s: impl Into<String>) {
    LOG.lock().unwrap().push(s.into());
}
fn log_take() -> String {
    std::mem::take(&mut *LOG.lock().unwrap()).join(";")
}

struct TokState {
    mode: i32,
    args: Vec<String>,
}

unsafe extern "C" fn tok_create(
    p_ctx: *mut c_void,
    az_arg: *mut *const c_char,
    n_arg: c_int,
    pp_out: *mut *mut Fts5Tokenizer,
) -> c_int {
    let mode = if p_ctx.is_null() { 0 } else { p_ctx as usize as i32 };
    COUNT_CREATE.fetch_add(1, SeqCst);
    let mut args = Vec::new();
    for i in 0..n_arg as isize {
        let p = *az_arg.offset(i);
        if !p.is_null() {
            args.push(CStr::from_ptr(p).to_string_lossy().into_owned());
        } else {
            args.push("<NULL>".to_string());
        }
    }
    if mode == 10 {
        return SQLITE_ERROR;
    }
    if mode == 11 {
        return SQLITE_NOMEM;
    }
    let st = Box::new(TokState { mode, args });
    *pp_out = Box::into_raw(st).cast();
    SQLITE_OK
}

unsafe extern "C" fn tok_delete(p: *mut Fts5Tokenizer) {
    COUNT_DELETE.fetch_add(1, SeqCst);
    if !p.is_null() {
        drop(Box::from_raw(p.cast::<TokState>()));
    }
}

unsafe extern "C" fn tok_tokenize(
    p_tok: *mut Fts5Tokenizer,
    p_ctx: *mut c_void,
    flags: c_int,
    p_text: *const c_char,
    n_text: c_int,
    x_token: Option<
        unsafe extern "C" fn(*mut c_void, c_int, *const c_char, c_int, c_int, c_int) -> c_int,
    >,
) -> c_int {
    let st = &*(p_tok.cast::<TokState>());
    let x_token = x_token.unwrap();
    let bytes = if p_text.is_null() || n_text <= 0 {
        &[][..]
    } else {
        std::slice::from_raw_parts(p_text.cast::<u8>(), n_text as usize)
    };
    if st.mode == 1 {
        log_push(format!("tok(flags={flags},len={})", bytes.len()));
    }
    if st.mode == 2 {
        // colocated synonyms: "big" -> "big" + colocated "large"
        let mut start = None;
        for (i, &b) in bytes.iter().chain(std::iter::once(&b' ')).enumerate() {
            if b.is_ascii_alphanumeric() {
                start.get_or_insert(i);
            } else if let Some(s) = start.take() {
                let w = bytes[s..i].to_ascii_lowercase();
                let rc = x_token(p_ctx, 0, w.as_ptr().cast(), w.len() as c_int, s as c_int, i as c_int);
                if rc != SQLITE_OK {
                    return rc;
                }
                if w == b"big" && (flags & FTS5_TOKENIZE_DOCUMENT != 0) {
                    let syn = b"large";
                    let rc = x_token(
                        p_ctx,
                        FTS5_TOKEN_COLOCATED,
                        syn.as_ptr().cast(),
                        syn.len() as c_int,
                        s as c_int,
                        i as c_int,
                    );
                    if rc != SQLITE_OK {
                        return rc;
                    }
                }
            }
        }
        return SQLITE_OK;
    }
    if st.mode == 3 {
        // multi-expansion: split on '_' or uppercase boundary inside ASCII words
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i].is_ascii_alphanumeric() {
                let s = i;
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_lowercase() {
                    i += 1;
                }
                let w = bytes[s..i].to_ascii_lowercase();
                let rc = x_token(p_ctx, 0, w.as_ptr().cast(), w.len() as c_int, s as c_int, i as c_int);
                if rc != SQLITE_OK {
                    return rc;
                }
            } else {
                i += 1;
            }
        }
        return SQLITE_OK;
    }
    if st.mode == 4 {
        // UTF-8 word tokenizer splitting on ASCII space
        let mut start = None;
        for (i, &b) in bytes.iter().chain(std::iter::once(&b' ')).enumerate() {
            if b != b' ' {
                start.get_or_insert(i);
            } else if let Some(s) = start.take() {
                let w = &bytes[s..i];
                let rc = x_token(p_ctx, 0, w.as_ptr().cast(), w.len() as c_int, s as c_int, i as c_int);
                if rc != SQLITE_OK {
                    return rc;
                }
            }
        }
        return SQLITE_OK;
    }
    if st.mode == 5 {
        // error on 2nd token
        let mut count = 0;
        let mut start = None;
        for (i, &b) in bytes.iter().chain(std::iter::once(&b' ')).enumerate() {
            if b.is_ascii_alphanumeric() {
                start.get_or_insert(i);
            } else if let Some(s) = start.take() {
                count += 1;
                if count == 2 {
                    return SQLITE_ERROR;
                }
                let w = bytes[s..i].to_ascii_lowercase();
                let rc = x_token(p_ctx, 0, w.as_ptr().cast(), w.len() as c_int, s as c_int, i as c_int);
                if rc != SQLITE_OK {
                    return rc;
                }
            }
        }
        return SQLITE_OK;
    }
    if st.mode == 6 {
        log_push(format!("args=[{}]", st.args.join(",")));
    }
    // default whitespace/alnum lowercase
    let mut start = None;
    for (i, &b) in bytes.iter().chain(std::iter::once(&b' ')).enumerate() {
        if b.is_ascii_alphanumeric() {
            start.get_or_insert(i);
        } else if let Some(s) = start.take() {
            let w = bytes[s..i].to_ascii_lowercase();
            let rc = x_token(p_ctx, 0, w.as_ptr().cast(), w.len() as c_int, s as c_int, i as c_int);
            if rc != SQLITE_OK {
                return rc;
            }
        }
    }
    SQLITE_OK
}

unsafe extern "C" fn tok_tokenize_v2(
    p_tok: *mut Fts5Tokenizer,
    p_ctx: *mut c_void,
    flags: c_int,
    p_text: *const c_char,
    n_text: c_int,
    p_loc: *const c_char,
    n_loc: c_int,
    x_token: Option<
        unsafe extern "C" fn(*mut c_void, c_int, *const c_char, c_int, c_int, c_int) -> c_int,
    >,
) -> c_int {
    let loc = if p_loc.is_null() || n_loc <= 0 {
        ""
    } else {
        std::str::from_utf8(std::slice::from_raw_parts(p_loc.cast::<u8>(), n_loc as usize)).unwrap_or("?")
    };
    if flags & FTS5_TOKENIZE_DOCUMENT != 0 {
        log_push(format!("v2(flags={flags},loc={loc})"));
    }
    tok_tokenize(p_tok, p_ctx, flags, p_text, n_text, x_token)
}

unsafe fn reg_tok(api: *mut fts5_api, name: &CStr, mode: usize) -> c_int {
    let tok = fts5_tokenizer {
        xCreate: Some(tok_create),
        xDelete: Some(tok_delete),
        xTokenize: Some(tok_tokenize),
    };
    (*api).xCreateTokenizer.unwrap()(
        api,
        name.as_ptr(),
        mode as *mut c_void,
        &tok as *const fts5_tokenizer as *mut fts5_tokenizer,
        None,
    )
}

unsafe fn set_text_res(ctx: *mut sqlite3_context, s: &str) {
    let cs = CString::new(s).unwrap();
    sqlite3_result_text(ctx, cs.as_ptr(), s.len() as c_int, SQLITE_TRANSIENT());
}

unsafe extern "C" fn aux_tok_cb(
    p_ctx: *mut c_void,
    flags: c_int,
    p_tok: *const c_char,
    n_tok: c_int,
    i_start: c_int,
    i_end: c_int,
) -> c_int {
    let out = &mut *(p_ctx.cast::<Vec<String>>());
    let s = if p_tok.is_null() || n_tok <= 0 {
        String::new()
    } else {
        String::from_utf8_lossy(std::slice::from_raw_parts(p_tok.cast::<u8>(), n_tok as usize)).into_owned()
    };
    out.push(format!("{flags}:{s}@{i_start}-{i_end}"));
    if out.len() == 2 && s == "stop" {
        return SQLITE_DONE;
    }
    if s == "boom" {
        return SQLITE_ERROR;
    }
    SQLITE_OK
}

unsafe extern "C" fn aux_inspect(
    x: *const Fts5ExtensionApi,
    f: *mut Fts5Context,
    ctx: *mut sqlite3_context,
    n_arg: c_int,
    args: *mut *mut sqlite3_value,
) {
    let x = &*x;
    let mode = if n_arg > 0 {
        sqlite3_value_int(*args)
    } else {
        0
    };
    match mode {
        1 => {
            // xUserData
            let p = x.xUserData.unwrap()(f);
            set_text_res(ctx, if p.is_null() { "none" } else { "some" });
        }
        2 => {
            // column_count + row_count
            let cc = x.xColumnCount.unwrap()(f);
            let mut rc_rows: i64 = -99;
            let rc = x.xRowCount.unwrap()(f, &mut rc_rows);
            set_text_res(ctx, &format!("{cc}:{rc}:{rc_rows}"));
        }
        3 => {
            // xColumnTotalSize(0, 1, -1, 99, -2)
            let mut parts = Vec::new();
            for c in [0, 1, -1, 99, -2] {
                let mut sz: i64 = -77;
                let rc = x.xColumnTotalSize.unwrap()(f, c, &mut sz);
                parts.push(format!("{c}=({rc},{sz})"));
            }
            set_text_res(ctx, &parts.join(","));
        }
        4 => {
            // xColumnText & xColumnSize
            let mut parts = Vec::new();
            for c in [0, 1, 2, -1, 99] {
                let mut p: *const c_char = null_mut();
                let mut n: c_int = 0;
                let rc1 = x.xColumnText.unwrap()(f, c, &mut p, &mut n);
                let txt = if p.is_null() {
                    "NULL".to_string()
                } else {
                    String::from_utf8_lossy(std::slice::from_raw_parts(p.cast::<u8>(), n as usize)).into_owned()
                };
                let mut sz: i32 = -1;
                let rc2 = x.xColumnSize.unwrap()(f, c, &mut sz);
                parts.push(format!("{c}=({rc1},{n}:{txt}|{rc2},{sz})"));
            }
            set_text_res(ctx, &parts.join(";"));
        }
        5 => {
            // xPhraseCount & xPhraseSize
            let pc = x.xPhraseCount.unwrap()(f);
            let mut sizes = Vec::new();
            for i in 0..pc {
                sizes.push(x.xPhraseSize.unwrap()(f, i).to_string());
            }
            let oob = x.xPhraseSize.unwrap()(f, pc);
            set_text_res(ctx, &format!("pc={pc}:[{}]:oob={oob}", sizes.join(",")));
        }
        6 => {
            // xInstCount & xInst
            let mut n = -1;
            let rc = x.xInstCount.unwrap()(f, &mut n);
            let mut insts = Vec::new();
            for i in 0..n {
                let (mut p, mut c, mut o) = (-1, -1, -1);
                let irc = x.xInst.unwrap()(f, i, &mut p, &mut c, &mut o);
                insts.push(format!("{irc}:{p}.{c}.{o}"));
            }
            let (mut p, mut c, mut o) = (-1, -1, -1);
            let oob = x.xInst.unwrap()(f, n, &mut p, &mut c, &mut o);
            set_text_res(ctx, &format!("{rc}:{n}:[{}]:oob={oob}", insts.join(",")));
        }
        7 => {
            // xRowid
            sqlite3_result_int64(ctx, x.xRowid.unwrap()(f));
        }
        8 => {
            // xTokenize inside aux
            let mut out = Vec::<String>::new();
            let txt = if n_arg > 1 {
                CStr::from_ptr(sqlite3_value_text(*args.offset(1)).cast()).to_bytes()
            } else {
                b"alpha beta gamma"
            };
            let rc = x.xTokenize.unwrap()(
                f,
                txt.as_ptr().cast(),
                txt.len() as c_int,
                (&mut out as *mut Vec<String>).cast(),
                Some(aux_tok_cb),
            );
            set_text_res(ctx, &format!("rc={rc}:[{}]", out.join(",")));
        }
        9 => {
            // xQueryToken & xInstToken
            let pc = x.xPhraseCount.unwrap()(f);
            let mut qparts = Vec::new();
            for ip in 0..pc {
                let ps = x.xPhraseSize.unwrap()(f, ip);
                for it in 0..ps {
                    let mut p: *const c_char = null_mut();
                    let mut n: c_int = 0;
                    let rc = x.xQueryToken.unwrap()(f, ip, it, &mut p, &mut n);
                    let s = if p.is_null() {
                        "NULL".to_string()
                    } else {
                        String::from_utf8_lossy(std::slice::from_raw_parts(p.cast::<u8>(), n as usize)).into_owned()
                    };
                    qparts.push(format!("q({ip},{it})=({rc},{n}:{s})"));
                }
            }
            let mut inst_cnt = 0;
            let _ = x.xInstCount.unwrap()(f, &mut inst_cnt);
            let mut iparts = Vec::new();
            for idx in 0..inst_cnt {
                let mut p: *const c_char = null_mut();
                let mut n: c_int = 0;
                let rc = x.xInstToken.unwrap()(f, idx, 0, &mut p, &mut n);
                let s = if p.is_null() {
                    "NULL".to_string()
                } else {
                    String::from_utf8_lossy(std::slice::from_raw_parts(p.cast::<u8>(), n as usize)).into_owned()
                };
                iparts.push(format!("i({idx})=({rc},{n}:{s})"));
            }
            set_text_res(ctx, &format!("{}|{}", qparts.join(","), iparts.join(",")));
        }
        10 => {
            // xColumnLocale
            let x3 = &*(x as *const Fts5ExtensionApi).cast::<Fts5ExtensionApiV3>();
            let mut parts = Vec::new();
            for c in [0, 1] {
                let mut p: *const c_char = null_mut();
                let mut n: c_int = -1;
                let rc = x3.xColumnLocale.unwrap()(f, c, &mut p, &mut n);
                let s = if p.is_null() {
                    "NULL".to_string()
                } else {
                    String::from_utf8_lossy(std::slice::from_raw_parts(p.cast::<u8>(), n as usize)).into_owned()
                };
                parts.push(format!("{c}=({rc},{n}:{s})"));
            }
            set_text_res(ctx, &parts.join(","));
        }
        11 => {
            // xTokenize_v2
            let x3 = &*(x as *const Fts5ExtensionApi).cast::<Fts5ExtensionApiV3>();
            let mut out = Vec::<String>::new();
            let txt = b"Hello World";
            let loc = b"fr_FR";
            let rc = x3.xTokenize_v2.unwrap()(
                f,
                txt.as_ptr().cast(),
                txt.len() as c_int,
                loc.as_ptr().cast(),
                loc.len() as c_int,
                (&mut out as *mut Vec<String>).cast(),
                Some(aux_tok_cb),
            );
            set_text_res(ctx, &format!("rc={rc}:[{}]", out.join(",")));
        }
        12 => {
            // xSetAuxdata overwrite + xGetAuxdata(clear=0)
            unsafe extern "C" fn drop_i32(p: *mut c_void) {
                AUX_DROPS.fetch_add(1, SeqCst);
                drop(Box::from_raw(p.cast::<i32>()));
            }
            let prev = x.xGetAuxdata.unwrap()(f, 0);
            let prev_tag = if prev.is_null() { "none" } else { "some" };
            let r1 = x.xSetAuxdata.unwrap()(f, Box::into_raw(Box::new(1i32)).cast(), Some(drop_i32));
            let r2 = x.xSetAuxdata.unwrap()(f, Box::into_raw(Box::new(2i32)).cast(), Some(drop_i32));
            let d = AUX_DROPS.load(SeqCst);
            set_text_res(ctx, &format!("{prev_tag}:{r1}:{r2}:drops={d}"));
        }
        13 => {
            // xPhraseFirst (phrases 0 and 1)
            let pc = x.xPhraseCount.unwrap()(f);
            let mut parts = Vec::new();
            for p in 0..pc {
                let mut it: Fts5PhraseIter = std::mem::zeroed();
                let (mut col, mut off) = (-9, -9);
                let rc = x.xPhraseFirst.unwrap()(f, p, &mut it, &mut col, &mut off);
                parts.push(format!("p{p}=({rc},{col},{off})"));
            }
            set_text_res(ctx, &parts.join(","));
        }
        14 => {
            // xPhraseFirstColumn (phrases 0 and 1)
            let pc = x.xPhraseCount.unwrap()(f);
            let mut parts = Vec::new();
            for p in 0..pc {
                let mut it: Fts5PhraseIter = std::mem::zeroed();
                let mut col = -9;
                let rc = x.xPhraseFirstColumn.unwrap()(f, p, &mut it, &mut col);
                parts.push(format!("p{p}=({rc},{col})"));
            }
            set_text_res(ctx, &parts.join(","));
        }
        15 => {
            // xQueryPhrase
            unsafe extern "C" fn qp_cb(
                x2: *const Fts5ExtensionApi,
                f2: *mut Fts5Context,
                ud: *mut c_void,
            ) -> c_int {
                let x2 = &*x2;
                let out = &mut *(ud.cast::<Vec<String>>());
                let rid = x2.xRowid.unwrap()(f2);
                let mut inst = 0;
                let _ = x2.xInstCount.unwrap()(f2, &mut inst);
                out.push(format!("{rid}:{inst}"));
                if out.len() >= 10 {
                    return SQLITE_DONE;
                }
                SQLITE_OK
            }
            let phrase_idx = if n_arg > 1 { sqlite3_value_int(*args.offset(1)) } else { 0 };
            let mut hits = Vec::<String>::new();
            let rc = x.xQueryPhrase.unwrap()(
                f,
                phrase_idx,
                (&mut hits as *mut Vec<String>).cast(),
                Some(qp_cb),
            );
            set_text_res(ctx, &format!("rc={rc}:[{}]", hits.join(",")));
        }
        16 => {
            // xQueryPhrase nested inspection
            unsafe extern "C" fn qp_nested_cb(
                x2: *const Fts5ExtensionApi,
                f2: *mut Fts5Context,
                ud: *mut c_void,
            ) -> c_int {
                let x2 = &*x2;
                let out = &mut *(ud.cast::<Vec<String>>());
                let rid = x2.xRowid.unwrap()(f2);
                let cc = x2.xColumnCount.unwrap()(f2);
                let mut sz = -1;
                let rc_sz = x2.xColumnSize.unwrap()(f2, 0, &mut sz);
                let mut inst = -1;
                let rc_i = x2.xInstCount.unwrap()(f2, &mut inst);
                out.push(format!("{rid}:{cc}:{rc_sz}/{sz}:{rc_i}/{inst}"));
                SQLITE_OK
            }
            let mut hits = Vec::<String>::new();
            let rc = x.xQueryPhrase.unwrap()(
                f,
                0,
                (&mut hits as *mut Vec<String>).cast(),
                Some(qp_nested_cb),
            );
            set_text_res(ctx, &format!("rc={rc}:[{}]", hits.join(",")));
        }
        17 => {
            // rank function: negative xInstCount - rowid*0.001
            let mut n = 0;
            let _ = x.xInstCount.unwrap()(f, &mut n);
            let rid = x.xRowid.unwrap()(f);
            sqlite3_result_double(ctx, -(n as f64) + (rid as f64) * 0.001);
        }
        18 => {
            // xQueryPhrase abort with SQLITE_DONE / SQLITE_ERROR
            unsafe extern "C" fn qp_abort_cb(
                x2: *const Fts5ExtensionApi,
                f2: *mut Fts5Context,
                ud: *mut c_void,
            ) -> c_int {
                let x2 = &*x2;
                let st = &mut *(ud.cast::<(i32, Vec<String>)>());
                let rid = x2.xRowid.unwrap()(f2);
                st.1.push(rid.to_string());
                if st.0 == 1 && st.1.len() >= 2 {
                    return SQLITE_DONE;
                }
                if st.0 == 2 && st.1.len() >= 2 {
                    return SQLITE_ERROR;
                }
                SQLITE_OK
            }
            let stop_mode = if n_arg > 1 { sqlite3_value_int(*args.offset(1)) } else { 0 };
            let mut st = (stop_mode, Vec::<String>::new());
            let rc = x.xQueryPhrase.unwrap()(
                f,
                0,
                (&mut st as *mut (i32, Vec<String>)).cast(),
                Some(qp_abort_cb),
            );
            set_text_res(ctx, &format!("rc={rc}:[{}]", st.1.join(",")));
        }
        _ => set_text_res(ctx, "unknown_mode"),
    }
}

unsafe fn reg_aux(api: *mut fts5_api) {
    let rc = (*api).xCreateFunction.unwrap()(
        api,
        c"inspect".as_ptr(),
        null_mut(),
        Some(aux_inspect),
        None,
    );
    assert_eq!(rc, SQLITE_OK);
}

pub fn run(case: &str, _dir: &Path) -> Option<String> {
    if !CASES.contains(&case) {
        return None;
    }
    LOG.lock().unwrap().clear();
    COUNT_CREATE.store(0, SeqCst);
    COUNT_DELETE.store(0, SeqCst);
    AUX_DROPS.store(0, SeqCst);
    unsafe {
        let db = open_mem();
        let api = get_fts5_api(db);
        reg_aux(api);
        let out = match case {
            "fts5_tok_doc_query_prefix_aux" => {
                assert_eq!(reg_tok(api, c"t1", 1), SQLITE_OK);
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t1')");
                exec_ok(db, "INSERT INTO t VALUES ('hello world')");
                let r1 = fmt_rows(query_strs(db, "SELECT x FROM t WHERE t MATCH 'hello'"));
                let r2 = fmt_rows(query_strs(db, "SELECT x FROM t WHERE t MATCH 'hel*'"));
                let r3 = fmt_rows(query_strs(db, "SELECT inspect(t, 8, 'one two') FROM t WHERE t MATCH 'world'"));
                format!("r1={r1};r2={r2};r3={r3};log={}", log_take())
            }
            "fts5_tok_colocated" => {
                assert_eq!(reg_tok(api, c"t2", 2), SQLITE_OK);
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t2')");
                exec_ok(db, "INSERT INTO t VALUES ('big city lights'), ('small town')");
                let r1 = fmt_rows(query_strs(db, "SELECT rowid, inspect(t, 5), inspect(t, 6) FROM t WHERE t MATCH '\"large city\"' ORDER BY rowid"));
                let r2 = fmt_rows(query_strs(db, "SELECT rowid FROM t WHERE t MATCH 'big' ORDER BY rowid"));
                format!("{r1}||{r2}")
            }
            "fts5_tok_multi_expansion" => {
                assert_eq!(reg_tok(api, c"t3", 3), SQLITE_OK);
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t3')");
                exec_ok(db, "INSERT INTO t VALUES ('camelCaseToken'), ('foo_barBaz')");
                fmt_rows(query_strs(
                    db,
                    "SELECT highlight(t, 0, '[', ']'), offsets(t) FROM t WHERE t MATCH 'case' ORDER BY rowid",
                ))
            }
            "fts5_tok_empty_input" => {
                assert_eq!(reg_tok(api, c"t0", 0), SQLITE_OK);
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t0')");
                exec_ok(db, "INSERT INTO t VALUES (''), ('   '), (NULL), ('ok')");
                fmt_rows(query_strs(db, "SELECT rowid, inspect(t, 4) FROM t WHERE t MATCH 'ok'"))
            }
            "fts5_tok_utf8_offsets" => {
                assert_eq!(reg_tok(api, c"t4", 4), SQLITE_OK);
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t4')");
                exec_ok(db, "INSERT INTO t VALUES ('héllo wörld 🚀 test')");
                fmt_rows(query_strs(
                    db,
                    "SELECT highlight(t, 0, '<', '>'), offsets(t), inspect(t, 6) FROM t WHERE t MATCH '🚀'",
                ))
            }
            "fts5_tok_args" => {
                assert_eq!(reg_tok(api, c"t6", 6), SQLITE_OK);
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize=\"t6 'arg1' arg2 'a''b'\")");
                log_take()
            }
            "fts5_tok_xcreate_error" => {
                assert_eq!(reg_tok(api, c"t10", 10), SQLITE_OK);
                assert_eq!(reg_tok(api, c"t11", 11), SQLITE_OK);
                let e1 = exec_res(db, "CREATE VIRTUAL TABLE a USING fts5(x, tokenize='t10')").unwrap_err();
                let e2 = exec_res(db, "CREATE VIRTUAL TABLE b USING fts5(x, tokenize='t11')").unwrap_err();
                format!("e1={e1};e2={e2};c={};d={}", COUNT_CREATE.load(SeqCst), COUNT_DELETE.load(SeqCst))
            }
            "fts5_tok_xtokenize_error" => {
                assert_eq!(reg_tok(api, c"t5", 5), SQLITE_OK);
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t5')");
                exec_ok(db, "INSERT INTO t VALUES ('single')");
                let e = exec_res(db, "INSERT INTO t VALUES ('first second third')").unwrap_err();
                let r = fmt_rows(query_strs(db, "SELECT count(*) FROM t"));
                format!("{e}||{r}")
            }
            "fts5_tok_xdelete_count" => {
                assert_eq!(reg_tok(api, c"t0", 0), SQLITE_OK);
                exec_ok(db, "CREATE VIRTUAL TABLE a USING fts5(x, tokenize='t0')");
                exec_ok(db, "CREATE VIRTUAL TABLE b USING fts5(x, tokenize='t0')");
                exec_ok(db, "DROP TABLE a");
                let after_drop = format!("c={};d={}", COUNT_CREATE.load(SeqCst), COUNT_DELETE.load(SeqCst));
                sqlite3_close(db);
                let after_close = format!("c={};d={}", COUNT_CREATE.load(SeqCst), COUNT_DELETE.load(SeqCst));
                return Some(format!("{after_drop}||{after_close}"));
            }
            "fts5_tok_v2_basic" => {
                let api2 = &*(api as *const fts5_api).cast::<Fts5ApiV2>();
                let tv2 = fts5_tokenizer_v2 {
                    iVersion: 2,
                    xCreate: Some(tok_create),
                    xDelete: Some(tok_delete),
                    xTokenize: Some(tok_tokenize_v2),
                };
                let rc = api2.xCreateTokenizer_v2.unwrap()(
                    api,
                    c"tv2".as_ptr(),
                    (0usize) as *mut c_void,
                    &tv2 as *const fts5_tokenizer_v2 as *mut fts5_tokenizer_v2,
                    None,
                );
                let mut found_ptr: *mut fts5_tokenizer_v2 = null_mut();
                let mut found_ud: *mut c_void = null_mut();
                let frc = api2.xFindTokenizer_v2.unwrap()(
                    api,
                    c"tv2".as_ptr(),
                    &mut found_ud,
                    &mut found_ptr,
                );
                let fver = if found_ptr.is_null() { -1 } else { (*found_ptr).iVersion };
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='tv2', locale=1)");
                exec_ok(db, "INSERT INTO t VALUES (fts5_locale('en_US', 'Hello World'))");
                let r = fmt_rows(query_strs(db, "SELECT x FROM t WHERE t MATCH 'hello'"));
                format!("rc={rc};frc={frc};fver={fver};r={r};log={}", log_take())
            }
            "fts5_tok_v2_bad_version" => {
                let api2 = &*(api as *const fts5_api).cast::<Fts5ApiV2>();
                let mut res = Vec::new();
                for ver in [1, 3, 0, -1] {
                    let tv2 = fts5_tokenizer_v2 {
                        iVersion: ver,
                        xCreate: Some(tok_create),
                        xDelete: Some(tok_delete),
                        xTokenize: Some(tok_tokenize_v2),
                    };
                    let rc = api2.xCreateTokenizer_v2.unwrap()(
                        api,
                        c"badv2".as_ptr(),
                        null_mut(),
                        &tv2 as *const fts5_tokenizer_v2 as *mut fts5_tokenizer_v2,
                        None,
                    );
                    res.push(format!("v{ver}={rc}"));
                }
                res.join(",")
            }
            "fts5_tok_replace_overwrite" => {
                assert_eq!(reg_tok(api, c"rep", 0), SQLITE_OK);
                assert_eq!(reg_tok(api, c"rep", 2), SQLITE_OK);
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='rep')");
                exec_ok(db, "INSERT INTO t VALUES ('big house')");
                fmt_rows(query_strs(db, "SELECT x FROM t WHERE t MATCH 'large'"))
            }
            "fts5_tok_find_builtin" => {
                let mut out = Vec::new();
                for name in [c"unicode61", c"ascii", c"porter", c"trigram", c"nonexistent"] {
                    let mut ft: fts5_tokenizer = std::mem::zeroed();
                    let mut ud: *mut c_void = null_mut();
                    let rc = (*api).xFindTokenizer.unwrap()(api, name.as_ptr(), &mut ud, &mut ft);
                    if rc == SQLITE_OK {
                        let mut tok = null_mut();
                        let crc = ft.xCreate.unwrap()(ud, null_mut(), 0, &mut tok);
                        let mut toks = Vec::<String>::new();
                        let input = b"Running runners";
                        let trc = ft.xTokenize.unwrap()(
                            tok,
                            (&mut toks as *mut Vec<String>).cast(),
                            FTS5_TOKENIZE_DOCUMENT,
                            input.as_ptr().cast(),
                            input.len() as c_int,
                            Some(aux_tok_cb),
                        );
                        ft.xDelete.unwrap()(tok);
                        out.push(format!("{}={rc}:{crc}:{trc}:[{}]", name.to_string_lossy(), toks.join(",")));
                    } else {
                        out.push(format!("{}={rc}", name.to_string_lossy()));
                    }
                }
                out.join(";")
            }
            "fts5_aux_user_data" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t VALUES ('a')");
                fmt_rows(query_strs(db, "SELECT inspect(t, 1) FROM t WHERE t MATCH 'a'"))
            }
            "fts5_aux_column_and_row_count" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(a, b, c)");
                exec_ok(db, "INSERT INTO t VALUES ('k1', 'k2', 'k3'), ('x', 'y', 'z'), ('k1', '', NULL)");
                exec_ok(db, "DELETE FROM t WHERE rowid = 2");
                fmt_rows(query_strs(db, "SELECT rowid, inspect(t, 2) FROM t WHERE t MATCH 'k1' ORDER BY rowid"))
            }
            "fts5_aux_column_total_size" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(a, b); INSERT INTO t VALUES ('one two', 'three'), ('four', 'five six seven')");
                fmt_rows(query_strs(db, "SELECT inspect(t, 3) FROM t WHERE t MATCH 'one'"))
            }
            "fts5_aux_column_text_and_size" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(a, b, c); INSERT INTO t VALUES ('alpha beta', '', NULL)");
                fmt_rows(query_strs(db, "SELECT inspect(t, 4) FROM t WHERE t MATCH 'alpha'"))
            }
            "fts5_aux_phrase_count_and_size" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t VALUES ('a b c d e')");
                let r1 = fmt_rows(query_strs(db, "SELECT inspect(t, 5) FROM t WHERE t MATCH '\"a b c\" OR NEAR(d e)'"));
                let r2 = fmt_rows(query_strs(db, "SELECT inspect(t, 5) FROM t WHERE t MATCH 'a AND d'"));
                format!("{r1}||{r2}")
            }
            "fts5_aux_inst_count_and_inst" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(a, b); INSERT INTO t VALUES ('x y x', 'y x')");
                fmt_rows(query_strs(db, "SELECT inspect(t, 6) FROM t WHERE t MATCH 'x OR y'"))
            }
            "fts5_aux_rowid" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t(rowid, x) VALUES (-5, 'hit'), (10, 'hit'), (1000000, 'hit')");
                fmt_rows(query_strs(db, "SELECT inspect(t, 7) FROM t WHERE t MATCH 'hit' ORDER BY rowid"))
            }
            "fts5_aux_xtok_inside_aux" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t VALUES ('k')");
                let r1 = fmt_rows(query_strs(db, "SELECT inspect(t, 8, 'one two three') FROM t WHERE t MATCH 'k'"));
                let r2 = fmt_rows(query_strs(db, "SELECT inspect(t, 8, 'one stop three') FROM t WHERE t MATCH 'k'"));
                let r3 = fmt_rows(query_strs(db, "SELECT inspect(t, 8, 'one boom three') FROM t WHERE t MATCH 'k'"));
                format!("{r1}||{r2}||{r3}")
            }
            "fts5_aux_query_token_and_inst_token" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='porter'); INSERT INTO t VALUES ('running runners walked')");
                fmt_rows(query_strs(db, "SELECT inspect(t, 9) FROM t WHERE t MATCH 'run* OR walk'"))
            }
            "fts5_aux_column_locale" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(a, b, locale=1); INSERT INTO t VALUES (fts5_locale('fr_FR', 'bonjour'), 'plain')");
                fmt_rows(query_strs(db, "SELECT inspect(t, 10) FROM t WHERE t MATCH 'bonjour'"))
            }
            "fts5_aux_xtokenize_v2" => {
                let api2 = &*(api as *const fts5_api).cast::<Fts5ApiV2>();
                let tv2 = fts5_tokenizer_v2 {
                    iVersion: 2,
                    xCreate: Some(tok_create),
                    xDelete: Some(tok_delete),
                    xTokenize: Some(tok_tokenize_v2),
                };
                api2.xCreateTokenizer_v2.unwrap()(
                    api,
                    c"tv2".as_ptr(),
                    null_mut(),
                    &tv2 as *const fts5_tokenizer_v2 as *mut fts5_tokenizer_v2,
                    None,
                );
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='tv2', locale=1); INSERT INTO t VALUES (fts5_locale('en_GB', 'hello'))");
                fmt_rows(query_strs(db, "SELECT inspect(t, 11) FROM t WHERE t MATCH 'hello'"))
            }
            "fts5_aux_auxdata_overwrite" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t VALUES ('z'), ('z'), ('z')");
                let r = fmt_rows(query_strs(db, "SELECT inspect(t, 12) FROM t WHERE t MATCH 'z' ORDER BY rowid"));
                format!("{r};final_drops={}", AUX_DROPS.load(SeqCst))
            }
            "fts5_aux_phrase_first_hit" => {
                let mut parts = Vec::new();
                for d in ["full", "column", "none"] {
                    exec_ok(db, &format!("CREATE VIRTUAL TABLE t_{d} USING fts5(a, b, detail={d}); INSERT INTO t_{d} VALUES ('no', 'x y'), ('z', 'w')"));
                    let r = fmt_rows(query_strs(db, &format!("SELECT rowid, inspect(t_{d}, 13) FROM t_{d} WHERE t_{d} MATCH 'x OR z' ORDER BY rowid")));
                    parts.push(format!("{d}:{r}"));
                }
                parts.join("||")
            }
            "fts5_aux_phrase_first_col_hit" => {
                let mut parts = Vec::new();
                for d in ["full", "column", "none"] {
                    exec_ok(db, &format!("CREATE VIRTUAL TABLE t_{d} USING fts5(a, b, detail={d}); INSERT INTO t_{d} VALUES ('no', 'x y'), ('z', 'w')"));
                    let r = fmt_rows(query_strs(db, &format!("SELECT rowid, inspect(t_{d}, 14) FROM t_{d} WHERE t_{d} MATCH 'x OR z' ORDER BY rowid")));
                    parts.push(format!("{d}:{r}"));
                }
                parts.join("||")
            }
            "fts5_aux_query_phrase_multi" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x)");
                exec_ok(db, "INSERT INTO t VALUES ('p q'), ('p'), ('q p')");
                exec_ok(db, "INSERT INTO t VALUES ('p r'), ('r')");
                let r1 = fmt_rows(query_strs(db, "SELECT inspect(t, 15, 0), inspect(t, 15, 1) FROM t WHERE t MATCH 'p OR q' LIMIT 1"));
                exec_ok(db, "INSERT INTO t(t) VALUES('optimize')");
                let r2 = fmt_rows(query_strs(db, "SELECT inspect(t, 15, 0), inspect(t, 15, 1) FROM t WHERE t MATCH 'p OR q' LIMIT 1"));
                format!("{r1}||{r2}")
            }
            "fts5_aux_query_phrase_nested" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(a, b); INSERT INTO t VALUES ('m n', 'o'), ('m m', 'p'), ('q', 'm')");
                fmt_rows(query_strs(db, "SELECT inspect(t, 16) FROM t WHERE t MATCH 'm' LIMIT 1"))
            }
            "fts5_aux_non_fts5_match_error" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t VALUES ('a')");
                fmt_rows(query_strs(db, "SELECT inspect(t, 2) FROM t"))
            }
            "fts5_aux_contentless" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x, content=''); INSERT INTO t(rowid, x) VALUES (1, 'hello world')");
                let r1 = fmt_rows(query_strs(db, "SELECT rowid, inspect(t, 4), inspect(t, 6) FROM t WHERE t MATCH 'hello'"));
                exec_ok(db, "CREATE TABLE ext(id INTEGER PRIMARY KEY, x TEXT); INSERT INTO ext VALUES (7, 'ext row'); CREATE VIRTUAL TABLE te USING fts5(x, content='ext', content_rowid='id'); INSERT INTO te(te) VALUES('rebuild')");
                let r2 = fmt_rows(query_strs(db, "SELECT rowid, inspect(te, 4), inspect(te, 6) FROM te WHERE te MATCH 'ext'"));
                format!("{r1}||{r2}")
            }
            "fts5_aux_order_by_rank" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t(t, rank) VALUES('rank', 'inspect(17)'); INSERT INTO t VALUES ('a'), ('a a a'), ('a a')");
                fmt_rows(query_strs(db, "SELECT rowid, round(rank, 4) FROM t WHERE t MATCH 'a' ORDER BY rank"))
            }
            "fts5_aux_xquery_phrase_abort_err" => {
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t VALUES ('k'), ('k'), ('k'), ('k')");
                let r1 = fmt_rows(query_strs(db, "SELECT inspect(t, 18, 1) FROM t WHERE t MATCH 'k' LIMIT 1"));
                let r2 = fmt_rows(query_strs(db, "SELECT inspect(t, 18, 2) FROM t WHERE t MATCH 'k' LIMIT 1"));
                format!("{r1}||{r2}")
            }
            "fts5_tok_colocated_offset_and_prefix" => {
                assert_eq!(reg_tok(api, c"t2", 2), SQLITE_OK);
                exec_ok(db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t2')");
                exec_ok(db, "INSERT INTO t VALUES ('big house'), ('tiny room')");
                fmt_rows(query_strs(db, "SELECT rowid, highlight(t, 0, '[', ']'), snippet(t, 0, '<', '>', '...', 5), offsets(t) FROM t WHERE t MATCH 'lar*'"))
            }
            "fts5_tok_find_v1_v2_cross" => {
                assert_eq!(reg_tok(api, c"cv1", 0), SQLITE_OK);
                let tv2 = fts5_tokenizer_v2 {
                    iVersion: 2,
                    xCreate: Some(tok_create),
                    xDelete: Some(tok_delete),
                    xTokenize: Some(tok_tokenize_v2),
                };
                let api2 = &*(api as *const fts5_api).cast::<Fts5ApiV2>();
                assert_eq!(api2.xCreateTokenizer_v2.unwrap()(api, c"cv2".as_ptr(), null_mut(), &tv2 as *const fts5_tokenizer_v2 as *mut fts5_tokenizer_v2, None), SQLITE_OK);
                let mut f1 = std::mem::zeroed();
                let mut ud1 = null_mut();
                let r1 = (*api).xFindTokenizer.unwrap()(api, c"cv2".as_ptr(), &mut ud1, &mut f1);
                let mut f2: *mut fts5_tokenizer_v2 = null_mut();
                let mut ud2 = null_mut();
                let r2 = api2.xFindTokenizer_v2.unwrap()(api, c"cv1".as_ptr(), &mut ud2, &mut f2);
                let v2 = if f2.is_null() { -1 } else { (*f2).iVersion };
                format!("v1_on_v2={r1};v2_on_v1={r2}:ver={v2}")
            }
            _ => unreachable!(),
        };
        if case != "fts5_tok_xdelete_count" {
            sqlite3_close(db);
        }
        Some(out)
    }
}
