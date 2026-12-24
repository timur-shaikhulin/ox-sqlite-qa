// ox-sqlite, through its safe API: what orig.rs does, call by call.
use crate::{esc, esc16, live, say, Api, Bind, Cb, Cmp, Fin, Fx, Held, Hook, Res, H};
use ox_sqlite::{
    fts5_api, sqlite3, sqlite3_blob, sqlite3_context, sqlite3_filename, sqlite3_stmt, sqlite3_str,
    sqlite3_value, Alloc, CarrayType, CheckpointMode, Error, Fts5Context, Fts5ExtensionApi,
    FunctionFlags, Handle, Library, Limit, ResultCode, Step, TextEncoding, TraceEvent, TraceFlags,
};
use std::any::Any;
use std::ffi::{CStr, CString};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;

type Ctx = Option<Handle<sqlite3_context>>;
type Db = Option<Handle<sqlite3>>;
type Text<'a> = Option<&'a CStr>;

fn code(r: Result<(), Error>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => e.code,
    }
}
fn text(t: Text) -> String {
    t.map_or("none".into(), |t| esc(t.to_bytes()))
}
fn text16(t: Option<Vec<u16>>) -> String {
    t.map_or("none".into(), |t| esc16(&t))
}
fn owned(t: Option<CString>) -> String {
    t.map_or("none".into(), |t| esc(t.to_bytes()))
}
fn bytes(t: Option<&[u8]>) -> String {
    t.map_or("none".into(), esc)
}
fn message(e: Error) -> String {
    e.message.map_or("none".into(), |m| esc(m.as_bytes()))
}
fn db_of(h: H) -> Handle<sqlite3> {
    match h {
        H::Db(d) => d,
        _ => panic!("not a connection"),
    }
}
fn st_of(h: H) -> Handle<sqlite3_stmt> {
    match h {
        H::St(d) => d,
        _ => panic!("not a statement"),
    }
}
fn ctx_of(h: H) -> Handle<sqlite3_context> {
    match h {
        H::Ctx(d) => d,
        _ => panic!("not a context"),
    }
}
fn val_of(h: H) -> Handle<sqlite3_value> {
    match h {
        H::Val(d) => d,
        _ => panic!("not a value"),
    }
}
fn blob_of(h: H) -> Handle<sqlite3_blob> {
    match h {
        H::Blob(d) => d,
        _ => panic!("not a blob handle"),
    }
}
fn str_of(h: H) -> Handle<sqlite3_str> {
    match h {
        H::Str(d) => d,
        _ => panic!("not a string"),
    }
}
fn mem_of(h: H) -> Handle<Alloc> {
    match h {
        H::Mem(d) => d,
        _ => panic!("not a block"),
    }
}

/// What fts5's callbacks count: when to stop, with what.
fn counter(stop: i32, with: i32) -> (Arc<AtomicI32>, impl Fn() -> i32) {
    let n = Arc::new(AtomicI32::new(0));
    let m = n.clone();
    (n, move || {
        if m.fetch_add(1, Ordering::SeqCst) + 1 == stop {
            with
        } else {
            0
        }
    })
}
fn probe_aux(
    l: &mut Library,
    x: Option<Handle<Fts5ExtensionApi>>,
    f: Option<Handle<Fts5Context>>,
    c: Ctx,
) {
    let (x, f, c) = (x.unwrap(), f.unwrap(), c.unwrap());
    say("row", l.Fts5ExtensionApi_xRowid(x, f));
    say("columns", l.Fts5ExtensionApi_xColumnCount(x, f));
    let (rc, n) = l.Fts5ExtensionApi_xRowCount(x, f);
    say("rows", format!("{rc},{n}"));
    for i in [-1, 0, 1, 2, 99] {
        let (rc, total) = l.Fts5ExtensionApi_xColumnTotalSize(x, f, i);
        let (rc2, size) = l.Fts5ExtensionApi_xColumnSize(x, f, i);
        say("sizes", format!("{i}:{rc},{total},{rc2},{size}"));
    }
    say("phrases", l.Fts5ExtensionApi_xPhraseCount(x, f));
    for i in [-1, 0, 1, 9] {
        say("phrase size", l.Fts5ExtensionApi_xPhraseSize(x, f, i));
    }
    let (rc, m) = l.Fts5ExtensionApi_xInstCount(x, f);
    say("inst", format!("{rc},{m}"));
    for i in -1..=m {
        let (rc, a, b, d) = l.Fts5ExtensionApi_xInst(x, f, i);
        say("inst", format!("{i}:{rc},{a},{b},{d}"));
    }
    for (s, stop, with) in [
        (&b"Two  words, h\xc3\xa9re"[..], 0, 0),
        (b"", 0, 0),
        (b"a b c", 2, 101),
        (b"a b c", 2, 7),
    ] {
        let (n, one) = counter(stop, with);
        let rc = l.Fts5ExtensionApi_xTokenize(
            x,
            f,
            s,
            Some(Box::new(
                move |_: &mut Library, flags: i32, t: &[u8], from: i32, to: i32| -> i32 {
                    say("token", format!("{flags}:{}:{from}:{to}", esc(t)));
                    one()
                },
            )),
        );
        say("tokenize", format!("{rc},{}", n.load(Ordering::SeqCst)));
    }
    for (i, stop, with) in [(0, 0, 0), (0, 1, 101), (0, 1, 1), (-1, 0, 0), (9, 0, 0)] {
        let (n, one) = counter(stop, with);
        let rc = l.Fts5ExtensionApi_xQueryPhrase(
            x,
            f,
            i,
            Some(Box::new(
                move |l: &mut Library,
                      x: Option<Handle<Fts5ExtensionApi>>,
                      f: Option<Handle<Fts5Context>>|
                      -> i32 {
                    let row = l.Fts5ExtensionApi_xRowid(x.unwrap(), f.unwrap());
                    say("phrase row", row);
                    one()
                },
            )),
        );
        say(
            "query phrase",
            format!("{i}:{rc},{}", n.load(Ordering::SeqCst)),
        );
    }
    for v in [1, 2] {
        let d: Option<Box<dyn Any + Send>> = Some(Box::new(Held::new(v)));
        let rc = l.Fts5ExtensionApi_xSetAuxdata(x, f, d);
        say("auxdata", format!("{rc}, live {}", live()));
    }
    let row = l.Fts5ExtensionApi_xRowid(x, f);
    l.sqlite3_result_int64(c, row);
}

impl Api for Library<'_> {
    fn open(&mut self, name: &str) -> H {
        H::Db(self.sqlite3_open(name).expect("open"))
    }
    fn close(&mut self, db: H) -> i32 {
        code(self.sqlite3_close(db_of(db)))
    }
    fn exec(&mut self, db: H, sql: &[u8], cb: Option<Cb>) -> (i32, String) {
        let d = db_of(db);
        let r = match cb {
            None => self.sqlite3_exec(d, sql, None),
            Some(cb) => self.sqlite3_exec(
                d,
                sql,
                Some(Box::new(
                    move |l: &mut Library, v: &[Option<&CStr>], names: &[Option<&CStr>]| -> i32 {
                        let row: Vec<String> = names
                            .iter()
                            .enumerate()
                            .map(|(i, n)| {
                                format!("{}={}", text(*n), text(v.get(i).copied().flatten()))
                            })
                            .collect();
                        cb(l, None, &row)
                    },
                )),
            ),
        };
        match r {
            Ok(()) => (0, "none".into()),
            Err(e) => (e.code, message(e)),
        }
    }
    fn prepare(&mut self, db: H, sql: Option<&[u8]>, wide: bool) -> (i32, Option<H>, usize) {
        let r = if wide {
            self.sqlite3_prepare16_v2(db_of(db), sql)
        } else {
            self.sqlite3_prepare_v2(db_of(db), sql)
        };
        match r {
            Ok((st, tail)) => (0, st.map(H::St), tail.len()),
            Err(e) => (e.code, None, 0),
        }
    }
    fn step(&mut self, st: H) -> i32 {
        match self.sqlite3_step(st_of(st)) {
            Ok(Step::Row) => 100,
            Ok(Step::Done) => 101,
            Err(e) => e.code,
        }
    }
    fn reset(&mut self, st: H) -> i32 {
        code(self.sqlite3_reset(st_of(st)))
    }
    fn finalize(&mut self, st: H) -> i32 {
        code(self.sqlite3_finalize(st_of(st)))
    }
    fn clear(&mut self, st: H) -> i32 {
        code(self.sqlite3_clear_bindings(st_of(st)))
    }
    fn transfer(&mut self, from: H, to: H) -> i32 {
        code(self.sqlite3_transfer_bindings(st_of(from), st_of(to)))
    }
    fn explain(&mut self, st: H, mode: i32) -> i32 {
        code(self.sqlite3_stmt_explain(st_of(st), mode))
    }
    fn next_stmt(&mut self, db: H, st: Option<H>) -> Option<H> {
        self.sqlite3_next_stmt(db_of(db), st.map(st_of)).map(H::St)
    }
    fn info(&mut self, db: H, what: &str) -> String {
        let d = db_of(db);
        match what {
            "errcode" => self.sqlite3_errcode(d).0.to_string(),
            "extended" => self.sqlite3_extended_errcode(d).0.to_string(),
            "errmsg" => text(self.sqlite3_errmsg(d)),
            "errmsg16" => text16(self.sqlite3_errmsg16(d)),
            "offset" => self.sqlite3_error_offset(d).to_string(),
            "changes" => self.sqlite3_changes(d).to_string(),
            "total" => self.sqlite3_total_changes(d).to_string(),
            "rowid" => self.sqlite3_last_insert_rowid(d).to_string(),
            "autocommit" => self.sqlite3_get_autocommit(d).to_string(),
            "interrupted" => self.sqlite3_is_interrupted(d).to_string(),
            _ => panic!("{what}"),
        }
    }
    fn set_errmsg(&mut self, db: H, rc: i32, msg: &[u8]) -> i32 {
        code(self.sqlite3_set_errmsg(db_of(db), rc, msg))
    }
    fn interrupt(&mut self, db: H) {
        self.sqlite3_interrupt(db_of(db))
    }
    fn schema(&mut self, db: H, what: &str, name: Option<&str>) -> i32 {
        match what {
            "txn" => self.sqlite3_txn_state(db_of(db), name).0,
            _ => self.sqlite3_db_readonly(db_of(db), name.unwrap()),
        }
    }
    fn db_name(&mut self, db: H, n: i32) -> String {
        text(self.sqlite3_db_name(db_of(db), n))
    }
    fn limit(&mut self, db: H, id: i32, v: i32) -> i32 {
        self.sqlite3_limit(db_of(db), Limit(id), v)
    }
    fn statement(&mut self, st: H, what: &str) -> String {
        let s = st_of(st);
        match what {
            "sql" => text(self.sqlite3_sql(s)),
            "expanded" => owned(self.sqlite3_expanded_sql(s)),
            "normalized" => text(self.sqlite3_normalized_sql(s)),
            "readonly" => self.sqlite3_stmt_readonly(s).to_string(),
            "busy" => self.sqlite3_stmt_busy(s).to_string(),
            "isexplain" => self.sqlite3_stmt_isexplain(s).to_string(),
            "parameters" => self.sqlite3_bind_parameter_count(s).to_string(),
            "columns" => self.sqlite3_column_count(s).to_string(),
            "data" => self.sqlite3_data_count(s).to_string(),
            _ => panic!("{what}"),
        }
    }
    fn parameter_name(&mut self, st: H, i: i32) -> String {
        text(self.sqlite3_bind_parameter_name(st_of(st), i))
    }
    fn parameter_index(&mut self, st: H, name: &[u8]) -> i32 {
        self.sqlite3_bind_parameter_index(st_of(st), name)
    }
    fn column(&mut self, st: H, i: i32, what: &str) -> String {
        let s = st_of(st);
        match what {
            "type" => self.sqlite3_column_type(s, i).0.to_string(),
            "int" => self.sqlite3_column_int(s, i).to_string(),
            "int64" => self.sqlite3_column_int64(s, i).to_string(),
            "double" => format!("{:?}", self.sqlite3_column_double(s, i)),
            "text" => text(self.sqlite3_column_text(s, i)),
            "text16" => text16(self.sqlite3_column_text16(s, i)),
            "bytes" => self.sqlite3_column_bytes(s, i).to_string(),
            "bytes16" => self.sqlite3_column_bytes16(s, i).to_string(),
            "blob" => bytes(self.sqlite3_column_blob(s, i)),
            "name" => text(self.sqlite3_column_name(s, i)),
            "decltype" => text(self.sqlite3_column_decltype(s, i)),
            "database" => text(self.sqlite3_column_database_name(s, i)),
            "table" => text(self.sqlite3_column_table_name(s, i)),
            "origin" => text(self.sqlite3_column_origin_name(s, i)),
            _ => panic!("{what}"),
        }
    }
    fn value(&mut self, v: H, what: &str) -> String {
        let v = val_of(v);
        match what {
            "type" => self.sqlite3_value_type(v).0.to_string(),
            "numeric" => self.sqlite3_value_numeric_type(v).0.to_string(),
            "int" => self.sqlite3_value_int(v).to_string(),
            "int64" => self.sqlite3_value_int64(v).to_string(),
            "double" => format!("{:?}", self.sqlite3_value_double(v)),
            "text" => text(self.sqlite3_value_text(v)),
            "text16" => text16(self.sqlite3_value_text16(v)),
            "bytes" => self.sqlite3_value_bytes(v).to_string(),
            "bytes16" => self.sqlite3_value_bytes16(v).to_string(),
            "blob" => bytes(self.sqlite3_value_blob(v)),
            "encoding" => self.sqlite3_value_encoding(v).0.to_string(),
            "subtype" => self.sqlite3_value_subtype(v).to_string(),
            "frombind" => self.sqlite3_value_frombind(v).to_string(),
            "nochange" => self.sqlite3_value_nochange(v).to_string(),
            _ => panic!("{what}"),
        }
    }
    fn value_dup(&mut self, v: H) -> Option<H> {
        self.sqlite3_value_dup(val_of(v)).map(H::Val)
    }
    fn value_free(&mut self, v: H) {
        self.sqlite3_value_free(val_of(v))
    }
    fn bind(&mut self, st: H, i: i32, v: Bind) -> i32 {
        let s = st_of(st);
        code(match v {
            Bind::Text(b) => self.sqlite3_bind_text(s, i, b),
            Bind::Text16(b) => self.sqlite3_bind_text16(s, i, b),
            Bind::Text64(b, enc) => self.sqlite3_bind_text64(s, i, b, TextEncoding(enc)),
            Bind::Blob(b) => self.sqlite3_bind_blob(s, i, b),
            Bind::Blob64(b) => self.sqlite3_bind_blob64(s, i, b),
            Bind::Zero(n) => self.sqlite3_bind_zeroblob(s, i, n),
            Bind::Zero64(n) => self.sqlite3_bind_zeroblob64(s, i, n),
            Bind::Int(v) => self.sqlite3_bind_int64(s, i, v),
            Bind::Real(v) => self.sqlite3_bind_double(s, i, v),
            Bind::Null => self.sqlite3_bind_null(s, i),
            Bind::Value(v) => self.sqlite3_bind_value(s, i, val_of(v)),
            Bind::Carray(b, n, t) => {
                let mut b = b.to_vec();
                self.sqlite3_carray_bind(s, i, &mut b, n, CarrayType(t))
            }
        })
    }
    fn result(&mut self, c: H, v: Res) -> i32 {
        let c = ctx_of(c);
        match v {
            Res::Text(b) => self.sqlite3_result_text(c, b),
            Res::Text64(b, enc) => self.sqlite3_result_text64(c, b, TextEncoding(enc)),
            Res::Blob64(b) => self.sqlite3_result_blob64(c, b),
            Res::Error(b) => self.sqlite3_result_error(c, b),
            Res::Code(rc) => self.sqlite3_result_error_code(c, rc),
            Res::TooBig => self.sqlite3_result_error_toobig(c),
            Res::NoMem => self.sqlite3_result_error_nomem(c),
            Res::Zero(n) => self.sqlite3_result_zeroblob(c, n),
            Res::Zero64(n) => return code(self.sqlite3_result_zeroblob64(c, n)),
            Res::Subtype(t) => self.sqlite3_result_subtype(c, t),
            Res::Int(v) => self.sqlite3_result_int64(c, v),
            Res::Real(v) => self.sqlite3_result_double(c, v),
            Res::Null => self.sqlite3_result_null(c),
            Res::Value(v) => self.sqlite3_result_value(c, val_of(v)),
        }
        0
    }
    fn add(&mut self, c: H, by: i64) -> Option<i64> {
        let b = self.sqlite3_aggregate_context(ctx_of(c), 8)?;
        let sum = i64::from_le_bytes(b[..8].try_into().unwrap()) + by;
        b[..8].copy_from_slice(&sum.to_le_bytes());
        Some(sum)
    }
    fn function(
        &mut self,
        db: H,
        name: &[u8],
        n: i32,
        enc: i32,
        f: Option<Fx>,
        s: Option<Fx>,
        e: Option<Fin>,
    ) -> i32 {
        type Udf = Box<dyn Fn(&mut Library, Ctx, &[Handle<sqlite3_value>]) + Send + Sync>;
        type End = Box<dyn Fn(&mut Library, Ctx) + Send + Sync>;
        fn udf(f: Option<Fx>) -> Option<Udf> {
            let f = f?;
            Some(Box::new(
                move |l: &mut Library, c: Ctx, v: &[Handle<sqlite3_value>]| {
                    let v: Vec<H> = v.iter().map(|v| H::Val(*v)).collect();
                    f(l, H::Ctx(c.unwrap()), &v)
                },
            ))
        }
        fn end(f: Option<Fin>) -> Option<End> {
            let f = f?;
            Some(Box::new(move |l: &mut Library, c: Ctx| {
                f(l, H::Ctx(c.unwrap()))
            }))
        }
        let enc = FunctionFlags(enc);
        code(self.sqlite3_create_function_v2(db_of(db), name, n, enc, udf(f), udf(s), end(e)))
    }
    fn collation(&mut self, db: H, name: &[u8], enc: u8, f: Option<Cmp>) -> i32 {
        let enc = TextEncoding(enc);
        code(match f {
            None => self.sqlite3_create_collation_v2(db_of(db), name, enc, None),
            Some(f) => self.sqlite3_create_collation_v2(
                db_of(db),
                name,
                enc,
                Some(Box::new(
                    move |l: &mut Library, a: &[u8], b: &[u8]| -> i32 { f(l, a, b) },
                )),
            ),
        })
    }
    fn overload(&mut self, db: H, name: &[u8], n: i32) -> i32 {
        code(self.sqlite3_overload_function(db_of(db), name, n))
    }
    fn hook(&mut self, db: H, k: Hook, cb: Option<Cb>) -> i32 {
        let d = db_of(db);
        // (one arm for each: the closures' types differ)
        match (k, cb) {
            (Hook::Update, None) => self.sqlite3_update_hook(d, None),
            (Hook::Update, Some(f)) => self.sqlite3_update_hook(
                d,
                Some(Box::new(
                    move |l: &mut Library, op: i32, z: Text, t: Text, row: i64| {
                        f(
                            l,
                            None,
                            &[op.to_string(), text(z), text(t), row.to_string()],
                        );
                    },
                )),
            ),
            (Hook::Commit, None) => self.sqlite3_commit_hook(d, None),
            (Hook::Commit, Some(f)) => self.sqlite3_commit_hook(
                d,
                Some(Box::new(move |l: &mut Library| -> i32 { f(l, None, &[]) })),
            ),
            (Hook::Rollback, None) => self.sqlite3_rollback_hook(d, None),
            (Hook::Rollback, Some(f)) => self.sqlite3_rollback_hook(
                d,
                Some(Box::new(move |l: &mut Library| {
                    f(l, None, &[]);
                })),
            ),
            (Hook::Wal, None) => self.sqlite3_wal_hook(d, None),
            (Hook::Wal, Some(f)) => self.sqlite3_wal_hook(
                d,
                Some(Box::new(
                    move |l: &mut Library, h: Db, z: Text, n: i32| -> i32 {
                        f(l, h.map(H::Db), &[text(z), n.to_string()])
                    },
                )),
            ),
            (Hook::Preupdate, None) => self.sqlite3_preupdate_hook(d, None),
            (Hook::Preupdate, Some(f)) => self.sqlite3_preupdate_hook(
                d,
                Some(Box::new(
                    move |l: &mut Library, h: Db, op: i32, z: Text, t: Text, a: i64, b: i64| {
                        f(
                            l,
                            h.map(H::Db),
                            &[
                                op.to_string(),
                                text(z),
                                text(t),
                                a.to_string(),
                                b.to_string(),
                            ],
                        );
                    },
                )),
            ),
            (Hook::Trace(mask), None) => {
                return code(self.sqlite3_trace_v2(d, TraceFlags(mask), None))
            }
            (Hook::Trace(mask), Some(f)) => {
                return code(self.sqlite3_trace_v2(
                    d,
                    TraceFlags(mask),
                    Some(Box::new(move |l: &mut Library, e: TraceEvent| -> i32 {
                        let (kind, about, what) = match e {
                            TraceEvent::Stmt { stmt, sql } => (1, H::St(stmt), esc(sql.to_bytes())),
                            TraceEvent::Profile { stmt, .. } => (2, H::St(stmt), String::new()),
                            TraceEvent::Row { stmt } => (4, H::St(stmt), String::new()),
                            TraceEvent::Close { db } => (8, H::Db(db), String::new()),
                            TraceEvent::Other(n) => panic!("trace event {n}"),
                        };
                        f(l, Some(about), &[kind.to_string(), what])
                    })),
                ))
            }
            (Hook::Progress(n), None) => self.sqlite3_progress_handler(d, n, None),
            (Hook::Progress(n), Some(f)) => self.sqlite3_progress_handler(
                d,
                n,
                Some(Box::new(move |l: &mut Library| -> i32 { f(l, None, &[]) })),
            ),
            (Hook::Busy, None) => return code(self.sqlite3_busy_handler(d, None)),
            (Hook::Busy, Some(f)) => {
                return code(self.sqlite3_busy_handler(
                    d,
                    Some(Box::new(move |l: &mut Library, n: i32| -> i32 {
                        f(l, None, &[n.to_string()])
                    })),
                ))
            }
            (Hook::Authorizer, None) => return code(self.sqlite3_set_authorizer(d, None)),
            (Hook::Authorizer, Some(f)) => {
                return code(self.sqlite3_set_authorizer(
                    d,
                    Some(Box::new(
                        move |l: &mut Library,
                              op: i32,
                              x: Text,
                              y: Text,
                              z: Text,
                              t: Text|
                              -> i32 {
                            f(
                                l,
                                None,
                                &[op.to_string(), text(x), text(y), text(z), text(t)],
                            )
                        },
                    )),
                ))
            }
            (Hook::Collation, None) => return code(self.sqlite3_collation_needed(d, None)),
            (Hook::Collation, Some(f)) => {
                return code(self.sqlite3_collation_needed(
                    d,
                    Some(Box::new(
                        move |l: &mut Library, h: Db, enc: i32, name: Text| {
                            f(l, h.map(H::Db), &[enc.to_string(), text(name)]);
                        },
                    )),
                ))
            }
            (Hook::Collation16, None) => return code(self.sqlite3_collation_needed16(d, None)),
            (Hook::Collation16, Some(f)) => {
                return code(self.sqlite3_collation_needed16(
                    d,
                    Some(Box::new(
                        move |l: &mut Library, h: Db, enc: i32, name: Option<&[u16]>| {
                            let name = name.map_or("none".into(), esc16);
                            f(l, h.map(H::Db), &[enc.to_string(), name]);
                        },
                    )),
                ))
            }
            (Hook::Unlock, None) => return code(self.sqlite3_unlock_notify(d, None)),
            (Hook::Unlock, Some(f)) => {
                return code(self.sqlite3_unlock_notify(
                    d,
                    Some(Box::new(move |l: &mut Library| {
                        f(l, None, &[]);
                    })),
                ))
            }
        }
        0
    }
    fn checkpoint(&mut self, db: H, name: Option<&str>, mode: i32) -> String {
        match self.sqlite3_wal_checkpoint_v2(db_of(db), name, CheckpointMode(mode)) {
            Ok((a, b)) => format!("0,{a},{b}"),
            Err(e) => e.code.to_string(),
        }
    }
    fn pure(&mut self, what: &str, a: &[u8], b: &[u8], n: i64) -> i64 {
        let r = match what {
            "strglob" => self.sqlite3_strglob(a, b),
            "strlike" => self.sqlite3_strlike(a, b, n as u32),
            "stricmp" => self.sqlite3_stricmp(a, b),
            "strnicmp" => self.sqlite3_strnicmp(a, b, n as i32),
            "complete" => self.sqlite3_complete(a),
            "complete16" => {
                let u: Vec<u16> = a
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                self.sqlite3_complete16(Some(&u))
            }
            "incomplete" => return self.sqlite3_incomplete(a),
            "keyword" => self.sqlite3_keyword_check(a, n as i32),
            "option" => self.sqlite3_compileoption_used(a),
            _ => panic!("{what}"),
        };
        r as i64
    }
    fn errstr(&mut self, rc: i32) -> String {
        text(self.sqlite3_errstr(ResultCode(rc)))
    }
    fn str_new(&mut self, db: Option<H>) -> Option<H> {
        self.sqlite3_str_new(db.map(db_of)).map(H::Str)
    }
    fn str_do(&mut self, s: H, what: &str, b: &[u8], n: i32) -> String {
        let s = str_of(s);
        match what {
            "append" => self.sqlite3_str_append(s, b),
            "appendall" => self.sqlite3_str_appendall(s, b),
            "char" => self.sqlite3_str_appendchar(s, n, b[0] as i8),
            "truncate" => self.sqlite3_str_truncate(s, n),
            "reset" => self.sqlite3_str_reset(s),
            "finish" => return owned(self.sqlite3_str_finish(s)),
            _ => panic!("{what}"),
        }
        let (n, rc) = (self.sqlite3_str_length(s), self.sqlite3_str_errcode(s));
        format!("{n},{rc},{}", text(self.sqlite3_str_value(s)))
    }
    fn memory(&mut self, what: &str, block: Option<H>, n: i64) -> Option<H> {
        let b = block.map(mem_of);
        let r = match what {
            "malloc" => self.sqlite3_malloc(n as i32),
            "malloc64" => self.sqlite3_malloc64(n as u64),
            "realloc" => self.sqlite3_realloc(b, n as i32),
            "realloc64" => self.sqlite3_realloc64(b, n as u64),
            "free" => {
                self.sqlite3_free(b.unwrap());
                None
            }
            _ => panic!("{what}"),
        };
        r.map(H::Mem)
    }
    fn msize(&mut self, block: H) -> u64 {
        self.sqlite3_msize(mem_of(block))
    }
    fn block_set(&mut self, block: H, n: usize, with: u8) {
        self.alloc_bytes(mem_of(block), n).fill(with)
    }
    fn block_is(&mut self, block: H, n: usize, with: u8) -> bool {
        self.alloc_bytes(mem_of(block), n)
            .iter()
            .all(|&c| c == with)
    }
    fn get_table(&mut self, db: H, sql: &[u8]) -> String {
        match self.sqlite3_get_table(db_of(db), sql) {
            Err(e) => {
                let code = e.code;
                format!("err {} {}", code, message(e))
            }
            Ok((v, r, c)) => {
                let v: Vec<String> = v.unwrap_or_default().into_iter().map(owned).collect();
                format!("{r}x{c}[{}]", v.join("|"))
            }
        }
    }
    fn metadata(&mut self, db: H, z: Option<&str>, t: &str, c: Option<&str>) -> String {
        match self.sqlite3_table_column_metadata(db_of(db), z, t, c) {
            Err(e) => format!("err {}", e.code),
            Ok((decl, coll, a, b, d)) => format!("{},{},{a},{b},{d}", text(decl), text(coll)),
        }
    }
    fn blob_open(&mut self, db: H, t: &str, c: &str, row: i64, w: i32) -> Result<H, i32> {
        match self.sqlite3_blob_open(db_of(db), "main", t, c, row, w) {
            Ok(b) => Ok(H::Blob(b)),
            Err(e) => Err(e.code),
        }
    }
    fn blob_read(&mut self, b: H, n: usize, at: i32) -> (i32, Vec<u8>) {
        let mut v = vec![0u8; n];
        let rc = code(self.sqlite3_blob_read(blob_of(b), &mut v, at));
        (rc, v)
    }
    fn blob_reopen(&mut self, b: H, row: i64) -> i32 {
        code(self.sqlite3_blob_reopen(blob_of(b), row))
    }
    fn blob_bytes(&mut self, b: H) -> i32 {
        self.sqlite3_blob_bytes(blob_of(b))
    }
    fn blob_close(&mut self, b: H) -> i32 {
        code(self.sqlite3_blob_close(blob_of(b)))
    }
    fn filename(&mut self, params: &[&str], ask: &[&str]) -> String {
        let v: Vec<CString> = params.iter().map(|s| CString::new(*s).unwrap()).collect();
        let z: Vec<&CStr> = v.iter().map(|s| s.as_c_str()).collect();
        let n = params.len() as i32 / 2;
        let f: Handle<sqlite3_filename> = self
            .sqlite3_create_filename("a.db", "a.db-journal", "a.db-wal", n, &z)
            .unwrap();
        let mut out = Vec::new();
        for a in ask {
            let t = text(self.sqlite3_uri_parameter(f, *a));
            let b = self.sqlite3_uri_boolean(f, *a, 0);
            let c = self.sqlite3_uri_boolean(f, *a, 7);
            let d = self.sqlite3_uri_int64(f, *a, -5);
            out.push(format!("{t},{b},{c},{d}"));
        }
        for i in -1..=n {
            out.push(text(self.sqlite3_uri_key(f, i)));
        }
        self.sqlite3_free_filename(f);
        out.join(" ")
    }
    fn fts5_probe(&mut self, db: H) -> i32 {
        let place = self.sqlite3_malloc64(8).unwrap();
        self.alloc_bytes(place, 8).fill(0);
        let st = self
            .sqlite3_prepare_v2(db_of(db), Some(b"SELECT fts5(?1)"))
            .unwrap()
            .0
            .unwrap();
        let p: Option<Box<dyn Any + Send>> = Some(Box::new(place));
        code(self.sqlite3_bind_pointer(st, 1, p, "fts5_api_ptr"));
        let _ = self.sqlite3_step(st);
        code(self.sqlite3_finalize(st));
        let api = self.handle_at::<fts5_api>(place.cast(), 0).unwrap();
        self.sqlite3_free(place);
        self.fts5_api_xCreateFunction(
            api,
            api,
            "probe",
            Some(Box::new(
                |l: &mut Library,
                 x: Option<Handle<Fts5ExtensionApi>>,
                 f: Option<Handle<Fts5Context>>,
                 c: Ctx,
                 _: &[Handle<sqlite3_value>]| probe_aux(l, x, f, c),
            )),
        )
    }
}
