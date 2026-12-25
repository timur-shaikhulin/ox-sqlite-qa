use crate::util::*;
use ox_sqlite::*;
use std::ffi::CStr;
use std::path::Path;
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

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

struct AuxDrop(#[allow(dead_code)] i32);
impl Drop for AuxDrop {
    fn drop(&mut self) {
        AUX_DROPS.fetch_add(1, SeqCst);
    }
}

fn make_tokenizer(mode: i32) -> fts5_tokenizer {
    let states: Arc<Mutex<std::collections::HashMap<Handle<Fts5Tokenizer>, TokState>>> = Default::default();
    let st_c = states.clone();
    let st_d = states.clone();
    let st_t = states;
    fts5_tokenizer {
        xCreate: Some(Arc::new(move |l: &mut Library, args: &[Option<&CStr>], out: &mut Option<Handle<Fts5Tokenizer>>| {
            COUNT_CREATE.fetch_add(1, SeqCst);
            let parsed: Vec<String> = args
                .iter()
                .map(|a| match a {
                    Some(c) => c.to_string_lossy().into_owned(),
                    None => "<NULL>".to_string(),
                })
                .collect();
            if mode == 10 {
                return SQLITE_ERROR;
            }
            if mode == 11 {
                return SQLITE_NOMEM;
            }
            let h = l.opaque::<Fts5Tokenizer>();
            st_c.lock().unwrap().insert(h, TokState { mode, args: parsed });
            *out = Some(h);
            SQLITE_OK
        })),
        xDelete: Some(Arc::new(move |l: &mut Library, p: Option<Handle<Fts5Tokenizer>>| {
            COUNT_DELETE.fetch_add(1, SeqCst);
            if let Some(h) = p {
                st_d.lock().unwrap().remove(&h);
                l.free_opaque(h);
            }
        })),
        xTokenize: Some(Arc::new(move |l: &mut Library, t: Option<Handle<Fts5Tokenizer>>, ctx: Option<Handle<Void>>, flags: i32, bytes: &[u8], x_token: Option<Handle<Func>>| {
            let x_token = x_token.unwrap();
            let (m, args) = {
                let g = st_t.lock().unwrap();
                let st = &g[&t.unwrap()];
                (st.mode, st.args.clone())
            };
            let bytes = bytes.to_vec();
            if m == 1 {
                log_push(format!("tok(flags={flags},len={})", bytes.len()));
            }
            if m == 2 {
                let mut start = None;
                for (i, &b) in bytes.iter().chain(std::iter::once(&b' ')).enumerate() {
                    if b.is_ascii_alphanumeric() {
                        start.get_or_insert(i);
                    } else if let Some(s) = start.take() {
                        let w = bytes[s..i].to_ascii_lowercase();
                        let rc = l.fts5_tokenizer_xTokenize_5(x_token, ctx, 0, &w, s as i32, i as i32);
                        if rc != SQLITE_OK {
                            return rc;
                        }
                        if w == b"big" && (flags & FTS5_TOKENIZE_DOCUMENT != 0) {
                            let rc = l.fts5_tokenizer_xTokenize_5(x_token, ctx, FTS5_TOKEN_COLOCATED, b"large", s as i32, i as i32);
                            if rc != SQLITE_OK {
                                return rc;
                            }
                        }
                    }
                }
                return SQLITE_OK;
            }
            if m == 3 {
                let mut i = 0;
                while i < bytes.len() {
                    if bytes[i].is_ascii_alphanumeric() {
                        let s = i;
                        i += 1;
                        while i < bytes.len() && bytes[i].is_ascii_lowercase() {
                            i += 1;
                        }
                        let w = bytes[s..i].to_ascii_lowercase();
                        let rc = l.fts5_tokenizer_xTokenize_5(x_token, ctx, 0, &w, s as i32, i as i32);
                        if rc != SQLITE_OK {
                            return rc;
                        }
                    } else {
                        i += 1;
                    }
                }
                return SQLITE_OK;
            }
            if m == 4 {
                let mut start = None;
                for (i, &b) in bytes.iter().chain(std::iter::once(&b' ')).enumerate() {
                    if b != b' ' {
                        start.get_or_insert(i);
                    } else if let Some(s) = start.take() {
                        let rc = l.fts5_tokenizer_xTokenize_5(x_token, ctx, 0, &bytes[s..i], s as i32, i as i32);
                        if rc != SQLITE_OK {
                            return rc;
                        }
                    }
                }
                return SQLITE_OK;
            }
            if m == 5 {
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
                        let rc = l.fts5_tokenizer_xTokenize_5(x_token, ctx, 0, &w, s as i32, i as i32);
                        if rc != SQLITE_OK {
                            return rc;
                        }
                    }
                }
                return SQLITE_OK;
            }
            if m == 6 {
                log_push(format!("args=[{}]", args.join(",")));
            }
            let mut start = None;
            for (i, &b) in bytes.iter().chain(std::iter::once(&b' ')).enumerate() {
                if b.is_ascii_alphanumeric() {
                    start.get_or_insert(i);
                } else if let Some(s) = start.take() {
                    let w = bytes[s..i].to_ascii_lowercase();
                    let rc = l.fts5_tokenizer_xTokenize_5(x_token, ctx, 0, &w, s as i32, i as i32);
                    if rc != SQLITE_OK {
                        return rc;
                    }
                }
            }
            SQLITE_OK
        })),
    }
}

fn make_tokenizer_v2(version: i32) -> fts5_tokenizer_v2 {
    fts5_tokenizer_v2 {
        iVersion: version,
        xCreate: Some(Arc::new(|l: &mut Library, _args: &[Option<&CStr>], out: &mut Option<Handle<Fts5Tokenizer>>| {
            COUNT_CREATE.fetch_add(1, SeqCst);
            *out = Some(l.opaque::<Fts5Tokenizer>());
            SQLITE_OK
        })),
        xDelete: Some(Arc::new(|l: &mut Library, p: Option<Handle<Fts5Tokenizer>>| {
            COUNT_DELETE.fetch_add(1, SeqCst);
            if let Some(h) = p {
                l.free_opaque(h);
            }
        })),
        xTokenize: Some(Arc::new(|l: &mut Library, _t: Option<Handle<Fts5Tokenizer>>, ctx: Option<Handle<Void>>, flags: i32, bytes: &[u8], loc: &[u8], x_token: Option<Handle<Func>>| {
            let loc_str = std::str::from_utf8(loc).unwrap_or("?");
            if flags & FTS5_TOKENIZE_DOCUMENT != 0 {
                log_push(format!("v2(flags={flags},loc={loc_str})"));
            }
            let x_token = x_token.unwrap();
            let bytes = bytes.to_vec();
            let mut start = None;
            for (i, &b) in bytes.iter().chain(std::iter::once(&b' ')).enumerate() {
                if b.is_ascii_alphanumeric() {
                    start.get_or_insert(i);
                } else if let Some(s) = start.take() {
                    let w = bytes[s..i].to_ascii_lowercase();
                    let rc = l.fts5_tokenizer_v2_xTokenize_7(x_token, ctx, 0, &w, s as i32, i as i32);
                    if rc != SQLITE_OK {
                        return rc;
                    }
                }
            }
            SQLITE_OK
        })),
    }
}

fn read_out_text(l: &Library, place: Handle<Alloc>, len: i32) -> String {
    match l.handle_at::<Text>(place.cast(), 0) {
        None => "NULL".to_string(),
        Some(h) => {
            let b = read_text_len(l, h, len.max(0) as usize);
            String::from_utf8_lossy(&b).into_owned()
        }
    }
}

fn aux_inspect(
    l: &mut Library,
    x: Option<Handle<Fts5ExtensionApi>>,
    f: Option<Handle<Fts5Context>>,
    ctx: Option<Handle<sqlite3_context>>,
    args: &[Handle<sqlite3_value>],
) {
    let (x, f, ctx) = (x.unwrap(), f.unwrap(), ctx.unwrap());
    let mode = if args.is_empty() { 0 } else { l.sqlite3_value_int(args[0]) };
    match mode {
        1 => {
            let p = l.Fts5ExtensionApi_xUserData(x, f);
            l.sqlite3_result_text(ctx, Some(if p.is_none() { b"none" } else { b"some" }));
        }
        2 => {
            let cc = l.Fts5ExtensionApi_xColumnCount(x, f);
            let (rc, rc_rows) = l.Fts5ExtensionApi_xRowCount(x, f);
            l.sqlite3_result_text(ctx, Some(format!("{cc}:{rc}:{rc_rows}").as_bytes()));
        }
        3 => {
            let mut parts = Vec::new();
            for c in [0, 1, -1, 99, -2] {
                let (rc, sz) = l.Fts5ExtensionApi_xColumnTotalSize(x, f, c);
                parts.push(format!("{c}=({rc},{sz})"));
            }
            l.sqlite3_result_text(ctx, Some(parts.join(",").as_bytes()));
        }
        4 => {
            let mut parts = Vec::new();
            let place = l.sqlite3_malloc64(8).unwrap();
            for c in [0, 1, 2, -1, 99] {
                l.alloc_bytes(place, 8).fill(0);
                let (rc1, n) = l.Fts5ExtensionApi_xColumnText(x, f, c, Some(place.cast()));
                let txt = read_out_text(l, place, n);
                let (rc2, sz) = l.Fts5ExtensionApi_xColumnSize(x, f, c);
                parts.push(format!("{c}=({rc1},{n}:{txt}|{rc2},{sz})"));
            }
            l.sqlite3_free(place);
            l.sqlite3_result_text(ctx, Some(parts.join(";").as_bytes()));
        }
        5 => {
            let pc = l.Fts5ExtensionApi_xPhraseCount(x, f);
            let mut sizes = Vec::new();
            for i in 0..pc {
                sizes.push(l.Fts5ExtensionApi_xPhraseSize(x, f, i).to_string());
            }
            let oob = l.Fts5ExtensionApi_xPhraseSize(x, f, pc);
            l.sqlite3_result_text(ctx, Some(format!("pc={pc}:[{}]:oob={oob}", sizes.join(",")).as_bytes()));
        }
        6 => {
            let (rc, n) = l.Fts5ExtensionApi_xInstCount(x, f);
            let mut insts = Vec::new();
            for i in 0..n {
                let (irc, p, c, o) = l.Fts5ExtensionApi_xInst(x, f, i);
                insts.push(format!("{irc}:{p}.{c}.{o}"));
            }
            let (oob, _, _, _) = l.Fts5ExtensionApi_xInst(x, f, n);
            l.sqlite3_result_text(ctx, Some(format!("{rc}:{n}:[{}]:oob={oob}", insts.join(",")).as_bytes()));
        }
        7 => {
            let rid = l.Fts5ExtensionApi_xRowid(x, f);
            l.sqlite3_result_int64(ctx, rid);
        }
        8 => {
            let txt = if args.len() > 1 {
                l.sqlite3_value_text(args[1]).unwrap().to_bytes().to_vec()
            } else {
                b"alpha beta gamma".to_vec()
            };
            let out = Arc::new(Mutex::new(Vec::<String>::new()));
            let out_c = out.clone();
            let rc = l.Fts5ExtensionApi_xTokenize(
                x,
                f,
                &txt,
                Some(Box::new(move |_l: &mut Library, flags: i32, tok: &[u8], s: i32, e: i32| {
                    let s_txt = String::from_utf8_lossy(tok).into_owned();
                    let mut g = out_c.lock().unwrap();
                    g.push(format!("{flags}:{s_txt}@{s}-{e}"));
                    if g.len() == 2 && s_txt == "stop" {
                        return SQLITE_DONE;
                    }
                    if s_txt == "boom" {
                        return SQLITE_ERROR;
                    }
                    SQLITE_OK
                })),
            );
            let list = out.lock().unwrap().join(",");
            l.sqlite3_result_text(ctx, Some(format!("rc={rc}:[{list}]").as_bytes()));
        }
        9 => {
            let pc = l.Fts5ExtensionApi_xPhraseCount(x, f);
            let place = l.sqlite3_malloc64(8).unwrap();
            let mut qparts = Vec::new();
            for ip in 0..pc {
                let ps = l.Fts5ExtensionApi_xPhraseSize(x, f, ip);
                for it in 0..ps {
                    l.alloc_bytes(place, 8).fill(0);
                    let (rc, n) = l.Fts5ExtensionApi_xQueryToken(x, f, ip, it, Some(place.cast()));
                    let s = read_out_text(l, place, n);
                    qparts.push(format!("q({ip},{it})=({rc},{n}:{s})"));
                }
            }
            let (_, inst_cnt) = l.Fts5ExtensionApi_xInstCount(x, f);
            let mut iparts = Vec::new();
            for idx in 0..inst_cnt {
                l.alloc_bytes(place, 8).fill(0);
                let (rc, n) = l.Fts5ExtensionApi_xInstToken(x, f, idx, 0, Some(place.cast()));
                let s = read_out_text(l, place, n);
                iparts.push(format!("i({idx})=({rc},{n}:{s})"));
            }
            l.sqlite3_free(place);
            l.sqlite3_result_text(ctx, Some(format!("{}|{}", qparts.join(","), iparts.join(",")).as_bytes()));
        }
        10 => {
            let place = l.sqlite3_malloc64(8).unwrap();
            let mut parts = Vec::new();
            for c in [0, 1] {
                l.alloc_bytes(place, 8).fill(0);
                let (rc, n) = l.Fts5ExtensionApi_xColumnLocale(x, f, c, Some(place.cast()));
                let s = read_out_text(l, place, n);
                parts.push(format!("{c}=({rc},{n}:{s})"));
            }
            l.sqlite3_free(place);
            l.sqlite3_result_text(ctx, Some(parts.join(",").as_bytes()));
        }
        11 => {
            let out = Arc::new(Mutex::new(Vec::<String>::new()));
            let out_c = out.clone();
            let rc = l.Fts5ExtensionApi_xTokenize_v2(
                x,
                f,
                b"Hello World",
                b"fr_FR",
                Some(Box::new(move |_l: &mut Library, flags: i32, tok: &[u8], s: i32, e: i32| {
                    let s_txt = String::from_utf8_lossy(tok).into_owned();
                    out_c.lock().unwrap().push(format!("{flags}:{s_txt}@{s}-{e}"));
                    SQLITE_OK
                })),
            );
            let list = out.lock().unwrap().join(",");
            l.sqlite3_result_text(ctx, Some(format!("rc={rc}:[{list}]").as_bytes()));
        }
        12 => {
            let prev = l.Fts5ExtensionApi_xGetAuxdata(x, f, 0);
            let prev_tag = if prev.is_none() { "none" } else { "some" };
            let r1 = l.Fts5ExtensionApi_xSetAuxdata(x, f, Some(Box::new(AuxDrop(1))));
            let r2 = l.Fts5ExtensionApi_xSetAuxdata(x, f, Some(Box::new(AuxDrop(2))));
            let d = AUX_DROPS.load(SeqCst);
            l.sqlite3_result_text(ctx, Some(format!("{prev_tag}:{r1}:{r2}:drops={d}").as_bytes()));
        }
        13 => {
            let pc = l.Fts5ExtensionApi_xPhraseCount(x, f);
            let it = l.alloc_record::<Fts5PhraseIter>().unwrap();
            let mut parts = Vec::new();
            for p in 0..pc {
                let (rc, col, off) = l.Fts5ExtensionApi_xPhraseFirst(x, f, p, it);
                parts.push(format!("p{p}=({rc},{col},{off})"));
            }
            l.free_record(it);
            l.sqlite3_result_text(ctx, Some(parts.join(",").as_bytes()));
        }
        14 => {
            let pc = l.Fts5ExtensionApi_xPhraseCount(x, f);
            let it = l.alloc_record::<Fts5PhraseIter>().unwrap();
            let mut parts = Vec::new();
            for p in 0..pc {
                let (rc, col) = l.Fts5ExtensionApi_xPhraseFirstColumn(x, f, p, it);
                parts.push(format!("p{p}=({rc},{col})"));
            }
            l.free_record(it);
            l.sqlite3_result_text(ctx, Some(parts.join(",").as_bytes()));
        }
        15 => {
            let phrase_idx = if args.len() > 1 { l.sqlite3_value_int(args[1]) } else { 0 };
            let hits = Arc::new(Mutex::new(Vec::<String>::new()));
            let hits_c = hits.clone();
            let rc = l.Fts5ExtensionApi_xQueryPhrase(
                x,
                f,
                phrase_idx,
                Some(Box::new(move |l: &mut Library, x2: Option<Handle<Fts5ExtensionApi>>, f2: Option<Handle<Fts5Context>>| {
                    let (x2, f2) = (x2.unwrap(), f2.unwrap());
                    let rid = l.Fts5ExtensionApi_xRowid(x2, f2);
                    let (_, inst) = l.Fts5ExtensionApi_xInstCount(x2, f2);
                    let mut g = hits_c.lock().unwrap();
                    g.push(format!("{rid}:{inst}"));
                    if g.len() >= 10 {
                        return SQLITE_DONE;
                    }
                    SQLITE_OK
                })),
            );
            let list = hits.lock().unwrap().join(",");
            l.sqlite3_result_text(ctx, Some(format!("rc={rc}:[{list}]").as_bytes()));
        }
        16 => {
            let hits = Arc::new(Mutex::new(Vec::<String>::new()));
            let hits_c = hits.clone();
            let rc = l.Fts5ExtensionApi_xQueryPhrase(
                x,
                f,
                0,
                Some(Box::new(move |l: &mut Library, x2: Option<Handle<Fts5ExtensionApi>>, f2: Option<Handle<Fts5Context>>| {
                    let (x2, f2) = (x2.unwrap(), f2.unwrap());
                    let rid = l.Fts5ExtensionApi_xRowid(x2, f2);
                    let cc = l.Fts5ExtensionApi_xColumnCount(x2, f2);
                    let (rc_sz, sz) = l.Fts5ExtensionApi_xColumnSize(x2, f2, 0);
                    let (rc_i, inst) = l.Fts5ExtensionApi_xInstCount(x2, f2);
                    hits_c.lock().unwrap().push(format!("{rid}:{cc}:{rc_sz}/{sz}:{rc_i}/{inst}"));
                    SQLITE_OK
                })),
            );
            let list = hits.lock().unwrap().join(",");
            l.sqlite3_result_text(ctx, Some(format!("rc={rc}:[{list}]").as_bytes()));
        }
        17 => {
            let (_, n) = l.Fts5ExtensionApi_xInstCount(x, f);
            let rid = l.Fts5ExtensionApi_xRowid(x, f);
            l.sqlite3_result_double(ctx, -(n as f64) + (rid as f64) * 0.001);
        }
        18 => {
            let stop_mode = if args.len() > 1 { l.sqlite3_value_int(args[1]) } else { 0 };
            let hits = Arc::new(Mutex::new(Vec::<String>::new()));
            let hits_c = hits.clone();
            let rc = l.Fts5ExtensionApi_xQueryPhrase(
                x,
                f,
                0,
                Some(Box::new(move |l: &mut Library, x2: Option<Handle<Fts5ExtensionApi>>, f2: Option<Handle<Fts5Context>>| {
                    let (x2, f2) = (x2.unwrap(), f2.unwrap());
                    let rid = l.Fts5ExtensionApi_xRowid(x2, f2);
                    let mut g = hits_c.lock().unwrap();
                    g.push(rid.to_string());
                    if stop_mode == 1 && g.len() >= 2 {
                        return SQLITE_DONE;
                    }
                    if stop_mode == 2 && g.len() >= 2 {
                        return SQLITE_ERROR;
                    }
                    SQLITE_OK
                })),
            );
            let list = hits.lock().unwrap().join(",");
            l.sqlite3_result_text(ctx, Some(format!("rc={rc}:[{list}]").as_bytes()));
        }
        _ => l.sqlite3_result_text(ctx, Some(b"unknown_mode")),
    }
}

pub fn run(case: &str, _dir: &Path) -> Option<String> {
    if !CASES.contains(&case) {
        return None;
    }
    LOG.lock().unwrap().clear();
    COUNT_CREATE.store(0, SeqCst);
    COUNT_DELETE.store(0, SeqCst);
    AUX_DROPS.store(0, SeqCst);

    let mut l = Library::new();
    let db = open_mem(&mut l);
    let api = get_fts5_api(&mut l, db);
    assert_eq!(l.fts5_api_xCreateFunction(api, api, c"inspect", Some(Box::new(aux_inspect))), SQLITE_OK);

    let out = match case {
        "fts5_tok_doc_query_prefix_aux" => {
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"t1", make_tokenizer(1)), SQLITE_OK);
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t1')");
            exec_ok(&mut l, db, "INSERT INTO t VALUES ('hello world')");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT x FROM t WHERE t MATCH 'hello'"));
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT x FROM t WHERE t MATCH 'hel*'"));
            let r3 = fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 8, 'one two') FROM t WHERE t MATCH 'world'"));
            format!("r1={r1};r2={r2};r3={r3};log={}", log_take())
        }
        "fts5_tok_colocated" => {
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"t2", make_tokenizer(2)), SQLITE_OK);
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t2')");
            exec_ok(&mut l, db, "INSERT INTO t VALUES ('big city lights'), ('small town')");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT rowid, inspect(t, 5), inspect(t, 6) FROM t WHERE t MATCH '\"large city\"' ORDER BY rowid"));
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT rowid FROM t WHERE t MATCH 'big' ORDER BY rowid"));
            format!("{r1}||{r2}")
        }
        "fts5_tok_multi_expansion" => {
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"t3", make_tokenizer(3)), SQLITE_OK);
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t3')");
            exec_ok(&mut l, db, "INSERT INTO t VALUES ('camelCaseToken'), ('foo_barBaz')");
            fmt_rows(query_strs(&mut l, db, "SELECT highlight(t, 0, '[', ']'), offsets(t) FROM t WHERE t MATCH 'case' ORDER BY rowid"))
        }
        "fts5_tok_empty_input" => {
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"t0", make_tokenizer(0)), SQLITE_OK);
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t0')");
            exec_ok(&mut l, db, "INSERT INTO t VALUES (''), ('   '), (NULL), ('ok')");
            fmt_rows(query_strs(&mut l, db, "SELECT rowid, inspect(t, 4) FROM t WHERE t MATCH 'ok'"))
        }
        "fts5_tok_utf8_offsets" => {
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"t4", make_tokenizer(4)), SQLITE_OK);
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t4')");
            exec_ok(&mut l, db, "INSERT INTO t VALUES ('héllo wörld 🚀 test')");
            fmt_rows(query_strs(&mut l, db, "SELECT highlight(t, 0, '<', '>'), offsets(t), inspect(t, 6) FROM t WHERE t MATCH '🚀'"))
        }
        "fts5_tok_args" => {
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"t6", make_tokenizer(6)), SQLITE_OK);
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize=\"t6 'arg1' arg2 'a''b'\")");
            log_take()
        }
        "fts5_tok_xcreate_error" => {
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"t10", make_tokenizer(10)), SQLITE_OK);
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"t11", make_tokenizer(11)), SQLITE_OK);
            let e1 = exec_res(&mut l, db, "CREATE VIRTUAL TABLE a USING fts5(x, tokenize='t10')").unwrap_err();
            let e2 = exec_res(&mut l, db, "CREATE VIRTUAL TABLE b USING fts5(x, tokenize='t11')").unwrap_err();
            format!("e1={e1};e2={e2};c={};d={}", COUNT_CREATE.load(SeqCst), COUNT_DELETE.load(SeqCst))
        }
        "fts5_tok_xtokenize_error" => {
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"t5", make_tokenizer(5)), SQLITE_OK);
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t5')");
            exec_ok(&mut l, db, "INSERT INTO t VALUES ('single')");
            let e = exec_res(&mut l, db, "INSERT INTO t VALUES ('first second third')").unwrap_err();
            let r = fmt_rows(query_strs(&mut l, db, "SELECT count(*) FROM t"));
            format!("{e}||{r}")
        }
        "fts5_tok_xdelete_count" => {
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"t0", make_tokenizer(0)), SQLITE_OK);
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE a USING fts5(x, tokenize='t0')");
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE b USING fts5(x, tokenize='t0')");
            exec_ok(&mut l, db, "DROP TABLE a");
            let after_drop = format!("c={};d={}", COUNT_CREATE.load(SeqCst), COUNT_DELETE.load(SeqCst));
            let _ = l.sqlite3_close(db);
            let after_close = format!("c={};d={}", COUNT_CREATE.load(SeqCst), COUNT_DELETE.load(SeqCst));
            return Some(format!("{after_drop}||{after_close}"));
        }
        "fts5_tok_v2_basic" => {
            let rc = l.fts5_api_xCreateTokenizer_v2(api, api, c"tv2", make_tokenizer_v2(2));
            let ud = l.sqlite3_malloc64(8).unwrap();
            l.alloc_bytes(ud, 8).fill(0);
            let (frc, found_ptr) = l.fts5_api_xFindTokenizer_v2(api, api, c"tv2", Some(ud.cast()));
            let fver = found_ptr.map_or(-1, |h| l.view(h).iVersion());
            l.sqlite3_free(ud);
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='tv2', locale=1)");
            exec_ok(&mut l, db, "INSERT INTO t VALUES (fts5_locale('en_US', 'Hello World'))");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT x FROM t WHERE t MATCH 'hello'"));
            format!("rc={rc};frc={frc};fver={fver};r={r};log={}", log_take())
        }
        "fts5_tok_v2_bad_version" => {
            let mut res = Vec::new();
            for ver in [1, 3, 0, -1] {
                let rc = l.fts5_api_xCreateTokenizer_v2(api, api, c"badv2", make_tokenizer_v2(ver));
                res.push(format!("v{ver}={rc}"));
            }
            res.join(",")
        }
        "fts5_tok_replace_overwrite" => {
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"rep", make_tokenizer(0)), SQLITE_OK);
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"rep", make_tokenizer(2)), SQLITE_OK);
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='rep')");
            exec_ok(&mut l, db, "INSERT INTO t VALUES ('big house')");
            fmt_rows(query_strs(&mut l, db, "SELECT x FROM t WHERE t MATCH 'large'"))
        }
        "fts5_tok_find_builtin" => {
            let mut out = Vec::new();
            let ft = l.alloc_record::<fts5_tokenizer>().unwrap();
            let ud = l.sqlite3_malloc64(8).unwrap();
            for name in [c"unicode61", c"ascii", c"porter", c"trigram", c"nonexistent"] {
                l.alloc_bytes(ud, 8).fill(0);
                let rc = l.fts5_api_xFindTokenizer(api, api, name, Some(ud.cast()), ft);
                if rc == SQLITE_OK {
                    let user = l.handle_at::<Void>(ud.cast(), 0);
                    let (crc, tok) = l.fts5_tokenizer_xCreate(ft, user, &[], 0);
                    let tok = tok.unwrap();
                    let toks = Arc::new(Mutex::new(Vec::<String>::new()));
                    let toks_c = toks.clone();
                    let trc = l.fts5_tokenizer_xTokenize(
                        ft,
                        tok,
                        None,
                        FTS5_TOKENIZE_DOCUMENT,
                        b"Running runners",
                        Some(Box::new(move |_l: &mut Library, _ctx: Option<Handle<Void>>, flags: i32, t: &[u8], s: i32, e: i32| {
                            let s_txt = String::from_utf8_lossy(t).into_owned();
                            toks_c.lock().unwrap().push(format!("{flags}:{s_txt}@{s}-{e}"));
                            SQLITE_OK
                        })),
                    );
                    l.fts5_tokenizer_xDelete(ft, tok);
                    let list = toks.lock().unwrap().join(",");
                    out.push(format!("{}={rc}:{crc}:{trc}:[{list}]", name.to_string_lossy()));
                } else {
                    out.push(format!("{}={rc}", name.to_string_lossy()));
                }
            }
            l.sqlite3_free(ud);
            l.free_record(ft);
            out.join(";")
        }
        "fts5_aux_user_data" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t VALUES ('a')");
            fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 1) FROM t WHERE t MATCH 'a'"))
        }
        "fts5_aux_column_and_row_count" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(a, b, c)");
            exec_ok(&mut l, db, "INSERT INTO t VALUES ('k1', 'k2', 'k3'), ('x', 'y', 'z'), ('k1', '', NULL)");
            exec_ok(&mut l, db, "DELETE FROM t WHERE rowid = 2");
            fmt_rows(query_strs(&mut l, db, "SELECT rowid, inspect(t, 2) FROM t WHERE t MATCH 'k1' ORDER BY rowid"))
        }
        "fts5_aux_column_total_size" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(a, b); INSERT INTO t VALUES ('one two', 'three'), ('four', 'five six seven')");
            fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 3) FROM t WHERE t MATCH 'one'"))
        }
        "fts5_aux_column_text_and_size" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(a, b, c); INSERT INTO t VALUES ('alpha beta', '', NULL)");
            fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 4) FROM t WHERE t MATCH 'alpha'"))
        }
        "fts5_aux_phrase_count_and_size" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t VALUES ('a b c d e')");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 5) FROM t WHERE t MATCH '\"a b c\" OR NEAR(d e)'"));
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 5) FROM t WHERE t MATCH 'a AND d'"));
            format!("{r1}||{r2}")
        }
        "fts5_aux_inst_count_and_inst" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(a, b); INSERT INTO t VALUES ('x y x', 'y x')");
            fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 6) FROM t WHERE t MATCH 'x OR y'"))
        }
        "fts5_aux_rowid" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t(rowid, x) VALUES (-5, 'hit'), (10, 'hit'), (1000000, 'hit')");
            fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 7) FROM t WHERE t MATCH 'hit' ORDER BY rowid"))
        }
        "fts5_aux_xtok_inside_aux" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t VALUES ('k')");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 8, 'one two three') FROM t WHERE t MATCH 'k'"));
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 8, 'one stop three') FROM t WHERE t MATCH 'k'"));
            let r3 = fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 8, 'one boom three') FROM t WHERE t MATCH 'k'"));
            format!("{r1}||{r2}||{r3}")
        }
        "fts5_aux_query_token_and_inst_token" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='porter'); INSERT INTO t VALUES ('running runners walked')");
            fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 9) FROM t WHERE t MATCH 'run* OR walk'"))
        }
        "fts5_aux_column_locale" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(a, b, locale=1); INSERT INTO t VALUES (fts5_locale('fr_FR', 'bonjour'), 'plain')");
            fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 10) FROM t WHERE t MATCH 'bonjour'"))
        }
        "fts5_aux_xtokenize_v2" => {
            assert_eq!(l.fts5_api_xCreateTokenizer_v2(api, api, c"tv2", make_tokenizer_v2(2)), SQLITE_OK);
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='tv2', locale=1); INSERT INTO t VALUES (fts5_locale('en_GB', 'hello'))");
            fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 11) FROM t WHERE t MATCH 'hello'"))
        }
        "fts5_aux_auxdata_overwrite" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t VALUES ('z'), ('z'), ('z')");
            let r = fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 12) FROM t WHERE t MATCH 'z' ORDER BY rowid"));
            format!("{r};final_drops={}", AUX_DROPS.load(SeqCst))
        }
        "fts5_aux_phrase_first_hit" => {
            let mut parts = Vec::new();
            for d in ["full", "column", "none"] {
                exec_ok(&mut l, db, &format!("CREATE VIRTUAL TABLE t_{d} USING fts5(a, b, detail={d}); INSERT INTO t_{d} VALUES ('no', 'x y'), ('z', 'w')"));
                let r = fmt_rows(query_strs(&mut l, db, &format!("SELECT rowid, inspect(t_{d}, 13) FROM t_{d} WHERE t_{d} MATCH 'x OR z' ORDER BY rowid")));
                parts.push(format!("{d}:{r}"));
            }
            parts.join("||")
        }
        "fts5_aux_phrase_first_col_hit" => {
            let mut parts = Vec::new();
            for d in ["full", "column", "none"] {
                exec_ok(&mut l, db, &format!("CREATE VIRTUAL TABLE t_{d} USING fts5(a, b, detail={d}); INSERT INTO t_{d} VALUES ('no', 'x y'), ('z', 'w')"));
                let r = fmt_rows(query_strs(&mut l, db, &format!("SELECT rowid, inspect(t_{d}, 14) FROM t_{d} WHERE t_{d} MATCH 'x OR z' ORDER BY rowid")));
                parts.push(format!("{d}:{r}"));
            }
            parts.join("||")
        }
        "fts5_aux_query_phrase_multi" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x)");
            exec_ok(&mut l, db, "INSERT INTO t VALUES ('p q'), ('p'), ('q p')");
            exec_ok(&mut l, db, "INSERT INTO t VALUES ('p r'), ('r')");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 15, 0), inspect(t, 15, 1) FROM t WHERE t MATCH 'p OR q' LIMIT 1"));
            exec_ok(&mut l, db, "INSERT INTO t(t) VALUES('optimize')");
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 15, 0), inspect(t, 15, 1) FROM t WHERE t MATCH 'p OR q' LIMIT 1"));
            format!("{r1}||{r2}")
        }
        "fts5_aux_query_phrase_nested" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(a, b); INSERT INTO t VALUES ('m n', 'o'), ('m m', 'p'), ('q', 'm')");
            fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 16) FROM t WHERE t MATCH 'm' LIMIT 1"))
        }
        "fts5_aux_non_fts5_match_error" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t VALUES ('a')");
            fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 2) FROM t"))
        }
        "fts5_aux_contentless" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x, content=''); INSERT INTO t(rowid, x) VALUES (1, 'hello world')");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT rowid, inspect(t, 4), inspect(t, 6) FROM t WHERE t MATCH 'hello'"));
            exec_ok(&mut l, db, "CREATE TABLE ext(id INTEGER PRIMARY KEY, x TEXT); INSERT INTO ext VALUES (7, 'ext row'); CREATE VIRTUAL TABLE te USING fts5(x, content='ext', content_rowid='id'); INSERT INTO te(te) VALUES('rebuild')");
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT rowid, inspect(te, 4), inspect(te, 6) FROM te WHERE te MATCH 'ext'"));
            format!("{r1}||{r2}")
        }
        "fts5_aux_order_by_rank" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t(t, rank) VALUES('rank', 'inspect(17)'); INSERT INTO t VALUES ('a'), ('a a a'), ('a a')");
            fmt_rows(query_strs(&mut l, db, "SELECT rowid, round(rank, 4) FROM t WHERE t MATCH 'a' ORDER BY rank"))
        }
        "fts5_aux_xquery_phrase_abort_err" => {
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x); INSERT INTO t VALUES ('k'), ('k'), ('k'), ('k')");
            let r1 = fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 18, 1) FROM t WHERE t MATCH 'k' LIMIT 1"));
            let r2 = fmt_rows(query_strs(&mut l, db, "SELECT inspect(t, 18, 2) FROM t WHERE t MATCH 'k' LIMIT 1"));
            format!("{r1}||{r2}")
        }
        "fts5_tok_colocated_offset_and_prefix" => {
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"t2", make_tokenizer(2)), SQLITE_OK);
            exec_ok(&mut l, db, "CREATE VIRTUAL TABLE t USING fts5(x, tokenize='t2')");
            exec_ok(&mut l, db, "INSERT INTO t VALUES ('big house'), ('tiny room')");
            fmt_rows(query_strs(&mut l, db, "SELECT rowid, highlight(t, 0, '[', ']'), snippet(t, 0, '<', '>', '...', 5), offsets(t) FROM t WHERE t MATCH 'lar*'"))
        }
        "fts5_tok_find_v1_v2_cross" => {
            assert_eq!(l.fts5_api_xCreateTokenizer(api, api, c"cv1", make_tokenizer(0)), SQLITE_OK);
            assert_eq!(l.fts5_api_xCreateTokenizer_v2(api, api, c"cv2", make_tokenizer_v2(2)), SQLITE_OK);
            let ft = l.alloc_record::<fts5_tokenizer>().unwrap();
            let ud = l.sqlite3_malloc64(8).unwrap();
            l.alloc_bytes(ud, 8).fill(0);
            let r1 = l.fts5_api_xFindTokenizer(api, api, c"cv2", Some(ud.cast()), ft);
            l.free_record(ft);
            l.alloc_bytes(ud, 8).fill(0);
            let (r2, f2) = l.fts5_api_xFindTokenizer_v2(api, api, c"cv1", Some(ud.cast()));
            let v2 = f2.map_or(-1, |h| l.view(h).iVersion());
            l.sqlite3_free(Some(ud));
            format!("v1_on_v2={r1};v2_on_v1={r2}:ver={v2}")
        }
        _ => unreachable!(),
    };
    let _ = l.sqlite3_close(db);
    Some(out)
}
