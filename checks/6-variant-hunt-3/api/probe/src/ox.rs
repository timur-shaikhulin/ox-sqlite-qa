// ox-sqlite, through its safe API.
use crate::{
    big_sql, big_sql16, big_text, live, log, say, take_log, Tok, BIG, BIG_TEXT, COUNT, HUGE,
};
use ox_sqlite::{
    sqlite3, sqlite3_changeset_iter, sqlite3_context, sqlite3_module, sqlite3_stmt, sqlite3_value,
    sqlite3_vtab, BackupStep, DeserializeFlags, Error, FunctionFlags, Handle, Library, Limit, Step,
    TextEncoding, TraceFlags,
};
use std::any::Any;
use std::ffi::{CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering;
use std::sync::Arc;

type Db = Handle<sqlite3>;
type Ctx = Option<Handle<sqlite3_context>>;
type Udf = Box<dyn Fn(&mut Library, Ctx, &[Handle<sqlite3_value>]) + Send + Sync>;
type Fin = Box<dyn Fn(&mut Library, Ctx) + Send + Sync>;
type Coll = Box<dyn Fn(&mut Library, &[u8], &[u8]) -> i32 + Send + Sync>;
type Conflict =
    Box<dyn Fn(&mut Library, i32, Option<Handle<sqlite3_changeset_iter>>) -> i32 + Send + Sync>;
type XCreate = dyn Fn(
        &mut Library,
        Option<Handle<sqlite3>>,
        &[Option<&CStr>],
        &mut Option<Handle<sqlite3_vtab>>,
        &mut Option<CString>,
    ) -> i32
    + Send
    + Sync;

const UTF8: FunctionFlags = FunctionFlags(1);

// ---- helpers

fn rc<T>(r: &Result<T, Error>) -> i32 {
    match r {
        Ok(_) => 0,
        Err(e) => e.code,
    }
}
fn step_rc(r: Result<Step, Error>) -> i32 {
    match r {
        Ok(Step::Row) => 100,
        Ok(Step::Done) => 101,
        Err(e) => e.code,
    }
}
fn msg(l: &mut Library, db: Db) -> String {
    match l.sqlite3_errmsg(db) {
        Some(m) => m.to_string_lossy().into_owned(),
        None => "NULL".into(),
    }
}
fn err(l: &mut Library, db: Db) {
    let c = l.sqlite3_errcode(db).0;
    say("errcode", c);
    let m = msg(l, db);
    say("errmsg", m);
}
fn open(l: &mut Library, path: &str) -> Db {
    l.sqlite3_open(path).expect("open")
}
fn step(l: &mut Library, st: Handle<sqlite3_stmt>) -> i32 {
    let r = l.sqlite3_step(st);
    step_rc(r)
}
fn prep(l: &mut Library, db: Db, sql: &str) -> Handle<sqlite3_stmt> {
    let (st, _) = l
        .sqlite3_prepare_v2(db, Some(sql.as_bytes()))
        .expect("prepare");
    st.expect("a statement")
}
fn exec(l: &mut Library, db: Db, sql: &str) -> i32 {
    let r = l.sqlite3_exec(db, sql, None);
    rc(&r)
}
fn column(l: &mut Library, st: Handle<sqlite3_stmt>, i: i32) -> String {
    match l.sqlite3_column_text(st, i) {
        Some(t) => t.to_string_lossy().into_owned(),
        None => "NULL".into(),
    }
}
fn q(l: &mut Library, db: Db, sql: &str) -> String {
    let st = match l.sqlite3_prepare_v2(db, Some(sql.as_bytes())) {
        Ok((Some(st), _)) => st,
        Ok((None, _)) => return "no statement".into(),
        Err(e) => {
            let m = msg(l, db);
            return format!("err {} {m}", e.code);
        }
    };
    let mut out = String::new();
    loop {
        let r = step(l, st);
        if r == 101 {
            break;
        }
        if r != 100 {
            let m = msg(l, db);
            out.push_str(&format!("err {r} {m}"));
            break;
        }
        let mut cols: Vec<String> = Vec::new();
        for i in 0..l.sqlite3_column_count(st) {
            cols.push(column(l, st, i));
        }
        out.push_str(&format!("[{}]", cols.join("|")));
    }
    let _ = l.sqlite3_finalize(st);
    out
}
/// A step that may panic: the panic is a line, and the case goes on, to show
/// what is left of the library.
fn guard(what: &str, f: impl FnOnce()) {
    if let Err(p) = catch_unwind(AssertUnwindSafe(f)) {
        let m = if let Some(s) = p.downcast_ref::<String>() {
            s.clone()
        } else if let Some(s) = p.downcast_ref::<&str>() {
            s.to_string()
        } else {
            "?".to_string()
        };
        say(what, format!("PANIC {m}"));
    }
}
fn image(l: &mut Library, dir: &str) -> Vec<u8> {
    let path = format!("{dir}/image.db");
    let db = open(l, &path);
    assert_eq!(
        exec(
            l,
            db,
            "CREATE TABLE t(a,b); INSERT INTO t VALUES(1,'x'),(2,'y');"
        ),
        0
    );
    let _ = l.sqlite3_close(db);
    std::fs::read(&path).unwrap()
}

// ---- callbacks

fn f_int() -> Udf {
    let t = Tok::new();
    Box::new(
        move |l: &mut Library, c: Ctx, _: &[Handle<sqlite3_value>]| {
            t.touch();
            l.sqlite3_result_int(c.unwrap(), 7);
        },
    )
}
/// The same without a count.
fn f_plain() -> Udf {
    Box::new(|l: &mut Library, c: Ctx, _: &[Handle<sqlite3_value>]| {
        l.sqlite3_result_int(c.unwrap(), 7)
    })
}
fn f_step() -> Udf {
    Box::new(|_: &mut Library, _: Ctx, _: &[Handle<sqlite3_value>]| {})
}
fn f_final() -> Fin {
    Box::new(|_: &mut Library, _: Ctx| {})
}
fn coll() -> Coll {
    let t = Tok::new();
    Box::new(move |_: &mut Library, a: &[u8], b: &[u8]| {
        t.touch();
        b.cmp(a) as i32
    })
}
fn entry_error(_: &mut Library, _: Option<Handle<sqlite3>>, e: &mut Option<CString>) -> i32 {
    *e = Some(CString::new(big_text(BIG_TEXT)).unwrap());
    1
}
fn entry_small_error(_: &mut Library, _: Option<Handle<sqlite3>>, e: &mut Option<CString>) -> i32 {
    *e = Some(CString::new("no").unwrap());
    1
}

// ---- cases

fn register_hooks(l: &mut Library, db: Db) {
    let t = Tok::new();
    l.sqlite3_commit_hook(
        db,
        Some(Box::new(move |_: &mut Library| {
            t.touch();
            0
        })),
    );
    let t = Tok::new();
    l.sqlite3_rollback_hook(db, Some(Box::new(move |_: &mut Library| t.touch())));
    let t = Tok::new();
    l.sqlite3_update_hook(
        db,
        Some(Box::new(
            move |_: &mut Library, _: i32, _: Option<&CStr>, _: Option<&CStr>, _: i64| t.touch(),
        )),
    );
    let t = Tok::new();
    l.sqlite3_progress_handler(
        db,
        1000,
        Some(Box::new(move |_: &mut Library| {
            t.touch();
            0
        })),
    );
    let t = Tok::new();
    l.sqlite3_busy_handler(
        db,
        Some(Box::new(move |_: &mut Library, _: i32| {
            t.touch();
            0
        })),
    )
    .expect("busy handler");
    let t = Tok::new();
    l.sqlite3_set_authorizer(
        db,
        Some(Box::new(
            move |_: &mut Library,
                  _: i32,
                  _: Option<&CStr>,
                  _: Option<&CStr>,
                  _: Option<&CStr>,
                  _: Option<&CStr>| {
                t.touch();
                0
            },
        )),
    )
    .expect("authorizer");
    let t = Tok::new();
    l.sqlite3_trace_v2(
        db,
        TraceFlags(1),
        Some(Box::new(move |_, _| {
            t.touch();
            0
        })),
    )
    .expect("trace");
}

fn zombie(l: &mut Library, case: &str) {
    for _ in 0..3 {
        let db = open(l, ":memory:");
        assert_eq!(
            exec(
                l,
                db,
                "CREATE TABLE t(a,b); INSERT INTO t VALUES(1,x'00112233');"
            ),
            0
        );
        match case {
            "zombie_collation" => l
                .sqlite3_create_collation(db, "revc", TextEncoding(1), Some(coll()))
                .expect("collation"),
            "zombie_hooks" => register_hooks(l, db),
            "control_zombie_v2" => {
                l.sqlite3_create_function_v2(db, "f", 0, UTF8, Some(f_int()), None, None)
                    .expect("function");
                l.sqlite3_create_collation_v2(db, "revc", TextEncoding(1), Some(coll()))
                    .expect("collation");
            }
            _ => l
                .sqlite3_create_function(db, "f", 0, UTF8, Some(f_int()), None, None)
                .expect("function"),
        }
        match case {
            "zombie_by_blob_close" => {
                let b = l
                    .sqlite3_blob_open(db, "main", "t", "b", 1, 0)
                    .expect("blob");
                let r = l.sqlite3_close_v2(db);
                say("close_v2", rc(&r));
                say("live_zombie", live());
                let r = l.sqlite3_blob_close(b);
                say("last", rc(&r));
            }
            "zombie_by_backup_finish" => {
                let dst = open(l, ":memory:");
                let b = l
                    .sqlite3_backup_init(dst, "main", db, "main")
                    .expect("backup");
                let r = match l.sqlite3_backup_step(b, 1) {
                    Ok(BackupStep::More) => 0,
                    Ok(BackupStep::Done) => 101,
                    Err(e) => e.code,
                };
                say("step", r);
                let r = l.sqlite3_close_v2(db);
                say("close_v2", rc(&r));
                say("live_zombie", live());
                let r = l.sqlite3_backup_finish(b);
                say("last", rc(&r));
                let _ = l.sqlite3_close(dst);
            }
            "control_finalize_then_close" => {
                let st = prep(l, db, "SELECT f() FROM t");
                say("step", step(l, st));
                say("live_open", live());
                let r = l.sqlite3_finalize(st);
                say("last", rc(&r));
                let r = l.sqlite3_close_v2(db);
                say("close_v2", rc(&r));
            }
            _ => {
                let st = prep(l, db, "SELECT a FROM t");
                say("step", step(l, st));
                let r = l.sqlite3_close_v2(db);
                say("close_v2", rc(&r));
                say("live_zombie", live());
                let r = l.sqlite3_finalize(st);
                say("last", rc(&r));
            }
        }
        say("live_after", live());
    }
}

fn say_open(l: &mut Library) {
    match l.sqlite3_open(":memory:") {
        Ok(_) => say("open", 0),
        Err(e) => {
            say("open", e.code);
            say("open_msg", e.message.unwrap_or_else(|| "NULL".into()));
        }
    }
}

fn text_error_over_limit(l: &mut Library, module: bool) {
    let keep = open(l, ":memory:");
    assert_eq!(
        exec(l, keep, "CREATE TABLE t(a); INSERT INTO t VALUES(1);"),
        0
    );
    if module {
        let f: Arc<XCreate> = Arc::new(
            |_: &mut Library,
             _: Option<Handle<sqlite3>>,
             _: &[Option<&CStr>],
             _: &mut Option<Handle<sqlite3_vtab>>,
             e: &mut Option<CString>|
             -> i32 {
                *e = Some(CString::new(big_text(BIG_TEXT)).unwrap());
                1
            },
        );
        let m = sqlite3_module {
            iVersion: 0,
            xCreate: Some(f.clone()),
            xConnect: Some(f),
            ..Default::default()
        };
        l.sqlite3_create_module_v2(keep, "m", m).expect("module");
        let used = l.sqlite3_memory_used();
        l.sqlite3_hard_heap_limit64(used + (1 << 20));
        guard("create", || {
            let r = q(l, keep, "CREATE VIRTUAL TABLE v USING m");
            say("create", r);
        });
        guard("other", || {
            l.sqlite3_hard_heap_limit64(0);
            let r = q(l, keep, "SELECT count(*) FROM t");
            say("other", r);
        });
        return;
    }
    l.sqlite3_auto_extension(Some(entry_error))
        .expect("auto_extension");
    let used = l.sqlite3_memory_used();
    l.sqlite3_hard_heap_limit64(used + (1 << 20));
    guard("open", || say_open(l));
    guard("other", || {
        l.sqlite3_hard_heap_limit64(0);
        l.sqlite3_reset_auto_extension();
        let r = q(l, keep, "SELECT count(*) FROM t");
        say("other", r);
    });
    guard("again", || {
        let r = match l.sqlite3_open(":memory:") {
            Ok(db) => q(l, db, "SELECT 1"),
            Err(e) => format!("open err {}", e.code),
        };
        say("again", r);
    });
}

fn changeset(l: &mut Library, db: Db, sql: &str) -> Vec<u8> {
    let s = l.sqlite3session_create(db, "main").expect("session");
    l.sqlite3session_attach(s, None).expect("attach");
    assert_eq!(exec(l, db, sql), 0);
    let v = l
        .sqlite3session_changeset(s)
        .expect("changeset")
        .expect("bytes");
    l.sqlite3session_delete(s);
    v
}

fn deser(l: &mut Library, db: Db, schema: &str, img: &[u8], flags: u32) -> i32 {
    let mut v = img.to_vec();
    let n = v.len() as i64;
    let r = l.sqlite3_deserialize(
        db,
        Some(schema),
        Some(&mut v[..]),
        n,
        DeserializeFlags(flags),
    );
    rc(&r)
}

pub fn run(case: &str, dir: &str) {
    let mut library = Library::new();
    let l = &mut library;
    match case {
        "zombie_function"
        | "zombie_collation"
        | "zombie_hooks"
        | "zombie_by_blob_close"
        | "zombie_by_backup_finish"
        | "control_zombie_v2"
        | "control_finalize_then_close" => zombie(l, case),

        "zombie_finalize_error" => {
            let db = open(l, ":memory:");
            assert_eq!(
                exec(l, db, "CREATE TABLE t(a UNIQUE); INSERT INTO t VALUES(1);"),
                0
            );
            let st = prep(l, db, "INSERT INTO t VALUES(1)");
            say("step", step(l, st));
            let r = l.sqlite3_close_v2(db);
            say("close_v2", rc(&r));
            let r = l.sqlite3_finalize(st);
            say("finalize", rc(&r));
            let again = open(l, ":memory:");
            say("again", q(l, again, "SELECT 1"));
        }
        "zombie_callbacks_at_the_end" => {
            let db = open(l, ":memory:");
            l.sqlite3_rollback_hook(db, Some(Box::new(|_: &mut Library| log("rollback"))));
            l.sqlite3_trace_v2(
                db,
                TraceFlags(8),
                Some(Box::new(|_, _| {
                    log("trace_close");
                    0
                })),
            )
            .expect("trace");
            assert_eq!(
                exec(l, db, "CREATE TABLE t(a); BEGIN; INSERT INTO t VALUES(1);"),
                0
            );
            let st = prep(l, db, "SELECT a FROM t");
            say("step", step(l, st));
            let r = l.sqlite3_close_v2(db);
            say("close_v2", rc(&r));
            say("log_close", take_log());
            let r = l.sqlite3_finalize(st);
            say("finalize", rc(&r));
            say("log_finalize", take_log());
        }

        "collation_v2_bad_encoding" => {
            let db = open(l, ":memory:");
            let r = l.sqlite3_create_collation_v2(db, "revc", TextEncoding(99), Some(coll()));
            say("rc", rc(&r));
            say("live", live());
            let r = l.sqlite3_close(db);
            say("close", rc(&r));
            say("live_closed", live());
        }
        "collation_v2_busy" => {
            let db = open(l, ":memory:");
            assert_eq!(
                exec(l, db, "CREATE TABLE t(a); INSERT INTO t VALUES('a'),('b');"),
                0
            );
            l.sqlite3_create_collation_v2(db, "revc", TextEncoding(1), Some(coll()))
                .expect("collation");
            let st = prep(l, db, "SELECT a FROM t ORDER BY a COLLATE revc");
            say("step", step(l, st));
            let r = l.sqlite3_create_collation_v2(db, "revc", TextEncoding(1), Some(coll()));
            say("rc", rc(&r));
            err(l, db);
            say("live", live());
            say("step", step(l, st));
            let _ = l.sqlite3_finalize(st);
            let r = l.sqlite3_close(db);
            say("close", rc(&r));
            say("live_closed", live());
        }
        "function_v2_refused" => {
            let db = open(l, ":memory:");
            let long = big_text(256);
            let r = l.sqlite3_create_function_v2(db, "f", 1001, UTF8, Some(f_int()), None, None);
            say("args", rc(&r));
            say("live", live());
            let r =
                l.sqlite3_create_function_v2(db, long.as_str(), 0, UTF8, Some(f_int()), None, None);
            say("name", rc(&r));
            say("live", live());
            let r =
                l.sqlite3_create_function_v2(db, "f", 0, UTF8, Some(f_int()), Some(f_step()), None);
            say("both", rc(&r));
            say("live", live());
            let r = l.sqlite3_create_function_v2(db, "f", 0, UTF8, Some(f_int()), None, None);
            say("good", rc(&r));
            let st = prep(l, db, "SELECT f() UNION ALL SELECT f()");
            say("step", step(l, st));
            let r = l.sqlite3_create_function_v2(db, "f", 0, UTF8, Some(f_int()), None, None);
            say("busy", rc(&r));
            say("live", live());
            let _ = l.sqlite3_finalize(st);
            let r = l.sqlite3_create_function_v2(db, "f", 0, UTF8, Some(f_int()), None, None);
            say("replace", rc(&r));
            say("live", live());
            let r = l.sqlite3_close(db);
            say("close", rc(&r));
            say("live_closed", live());
        }
        "bind_pointer_refused" => {
            let db = open(l, ":memory:");
            let st = prep(l, db, "SELECT ?1 IS NULL");
            let p: Box<dyn Any + Send> = Box::new(Tok::new());
            let r = l.sqlite3_bind_pointer(st, 2, Some(p), "t");
            say("range", rc(&r));
            say("live", live());
            let p: Box<dyn Any + Send> = Box::new(Tok::new());
            let r = l.sqlite3_bind_pointer(st, 1, Some(p), "t");
            say("good", rc(&r));
            say("live", live());
            say("step", step(l, st));
            let p: Box<dyn Any + Send> = Box::new(Tok::new());
            let r = l.sqlite3_bind_pointer(st, 1, Some(p), "t");
            say("active", rc(&r));
            say("live", live());
            let _ = l.sqlite3_finalize(st);
            say("live_end", live());
        }

        "autoext_error_text_over_heap_limit" => text_error_over_limit(l, false),
        "module_error_text_over_heap_limit" => text_error_over_limit(l, true),
        "control_autoext_error_text" => {
            l.sqlite3_auto_extension(Some(entry_small_error))
                .expect("auto_extension");
            say_open(l);
            l.sqlite3_reset_auto_extension();
            let db = open(l, ":memory:");
            say("again", q(l, db, "SELECT 1"));
        }

        "complete_big" | "control_complete_big_no_limit" => {
            let db = open(l, ":memory:");
            let t = CString::new(big_text(BIG)).unwrap();
            guard("complete", || {
                let r = l.sqlite3_complete(&t);
                say("complete", r);
            });
            guard("other", || {
                let r = q(l, db, "SELECT 1");
                say("other", r);
            });
        }
        "strglob_big" => {
            let db = open(l, ":memory:");
            let t = CString::new(big_text(BIG)).unwrap();
            guard("strglob", || {
                let r = l.sqlite3_strglob("a*", &t);
                say("strglob", r);
            });
            guard("other", || {
                let r = q(l, db, "SELECT 1");
                say("other", r);
            });
        }

        "exec_big_sql_limit"
        | "get_table_big_sql_limit"
        | "prepare16_big_sql_limit"
        | "control_exec_big_sql_no_ulimit" => {
            let db = open(l, ":memory:");
            l.sqlite3_limit(db, Limit::SQLITE_LIMIT_SQL_LENGTH, 1_000_000);
            if case == "prepare16_big_sql_limit" {
                let v = big_sql16();
                let r = l.sqlite3_prepare16_v2(db, Some(&v[..]));
                say("rc", rc(&r));
            } else {
                let s = CString::new(big_sql()).unwrap();
                if case == "get_table_big_sql_limit" {
                    let r = l.sqlite3_get_table(db, &s);
                    say("rc", rc(&r));
                } else {
                    let r = l.sqlite3_exec(db, &s, None);
                    say("rc", rc(&r));
                }
            }
            err(l, db);
            say("other", q(l, db, "SELECT 1"));
        }
        "bind_text_big_length_limit" => {
            let db = open(l, ":memory:");
            l.sqlite3_limit(db, Limit::SQLITE_LIMIT_LENGTH, 1_000_000);
            let st = prep(l, db, "SELECT typeof(?1)");
            let v = vec![b'a'; BIG];
            let r = l.sqlite3_bind_text(st, 1, Some(&v[..]));
            say("rc", rc(&r));
            err(l, db);
            say("step", step(l, st));
            say("typeof", column(l, st, 0));
        }
        "result_big_length_limit" => {
            let db = open(l, ":memory:");
            l.sqlite3_limit(db, Limit::SQLITE_LIMIT_LENGTH, 1_000_000);
            let t: Udf = Box::new(|l: &mut Library, c: Ctx, _: &[Handle<sqlite3_value>]| {
                let v = vec![b'a'; BIG];
                l.sqlite3_result_text(c.unwrap(), Some(&v[..]));
            });
            let e: Udf = Box::new(|l: &mut Library, c: Ctx, _: &[Handle<sqlite3_value>]| {
                let v = vec![b'a'; BIG];
                l.sqlite3_result_error(c.unwrap(), Some(&v[..]));
            });
            l.sqlite3_create_function_v2(db, "t", 0, UTF8, Some(t), None, None)
                .expect("function");
            l.sqlite3_create_function_v2(db, "e", 0, UTF8, Some(e), None, None)
                .expect("function");
            say("text", q(l, db, "SELECT length(t())"));
            let r = q(l, db, "SELECT length(e())");
            say("error_len", r.len());
            say("error", r.chars().take(60).collect::<String>());
            say("other", q(l, db, "SELECT 1"));
        }
        "result_int_around_huge_blob" => {
            let db = open(l, ":memory:");
            let a: Udf = Box::new(|l: &mut Library, c: Ctx, _: &[Handle<sqlite3_value>]| {
                let v = vec![0u8; HUGE];
                l.sqlite3_result_int(c.unwrap(), 5);
                l.sqlite3_result_blob64(c.unwrap(), Some(&v[..]));
            });
            let b: Udf = Box::new(|l: &mut Library, c: Ctx, _: &[Handle<sqlite3_value>]| {
                let v = vec![0u8; HUGE];
                l.sqlite3_result_blob64(c.unwrap(), Some(&v[..]));
                l.sqlite3_result_int(c.unwrap(), 5);
            });
            l.sqlite3_create_function_v2(db, "a", 0, UTF8, Some(a), None, None)
                .expect("function");
            l.sqlite3_create_function_v2(db, "b", 0, UTF8, Some(b), None, None)
                .expect("function");
            say("int_then_huge", q(l, db, "SELECT a()"));
            say("huge_then_int", q(l, db, "SELECT b()"));
        }

        "function_name_big" | "function_v2_name_big" | "window_name_big" => {
            let db = open(l, ":memory:");
            let name = big_text(BIG);
            let r = match case {
                "function_v2_name_big" => l.sqlite3_create_function_v2(
                    db,
                    name.as_str(),
                    0,
                    UTF8,
                    Some(f_int()),
                    None,
                    None,
                ),
                "window_name_big" => l.sqlite3_create_window_function(
                    db,
                    name.as_str(),
                    0,
                    UTF8,
                    Some(f_int()),
                    Some(f_final()),
                    Some(f_final()),
                    Some(f_step()),
                ),
                _ => {
                    l.sqlite3_create_function(db, name.as_str(), 0, UTF8, Some(f_int()), None, None)
                }
            };
            say("rc", rc(&r));
            say("live", live());
            say("other", q(l, db, "SELECT 1"));
        }

        "blob_write_big_preupdate" => {
            let db = open(l, &format!("{dir}/db"));
            assert_eq!(exec(l, db, "BEGIN"), 0);
            l.sqlite3_preupdate_hook(
                db,
                Some(Box::new(
                    |_: &mut Library,
                     _: Option<Handle<sqlite3>>,
                     _: i32,
                     _: Option<&CStr>,
                     _: Option<&CStr>,
                     _: i64,
                     _: i64| {
                        COUNT.fetch_add(1, Ordering::SeqCst);
                    },
                )),
            );
            let b = l
                .sqlite3_blob_open(db, "main", "t", "b", 1, 1)
                .expect("blob");
            let v = vec![b'z'; BIG];
            let r = l.sqlite3_blob_write(b, &v, 0);
            say("write", rc(&r));
            say("preupdate_calls", COUNT.load(Ordering::SeqCst));
            let r = l.sqlite3_blob_close(b);
            say("close", rc(&r));
            say("rollback", exec(l, db, "ROLLBACK"));
        }
        "blob_big_out_of_range" => {
            let db = open(l, &format!("{dir}/db"));
            let b = l
                .sqlite3_blob_open(db, "main", "t", "b", 1, 1)
                .expect("blob");
            let mut v = vec![b'z'; BIG];
            let r = l.sqlite3_blob_read(b, &mut v, -1);
            say("read_negative", rc(&r));
            let r = l.sqlite3_blob_read(b, &mut v, 1);
            say("read_past", rc(&r));
            say("untouched", v[0] == b'z' && v[BIG - 1] == b'z');
            let r = l.sqlite3_blob_write(b, &v, 1);
            say("write_past", rc(&r));
            err(l, db);
            let r = l.sqlite3_blob_read(b, &mut v[..4], 0);
            say("read_first", rc(&r));
            say("first_bytes", format!("{:?}", &v[..4]));
            let r = l.sqlite3_blob_close(b);
            say("close", rc(&r));
        }
        "blob_small_bounds" => {
            let db = open(l, ":memory:");
            assert_eq!(exec(l, db, "CREATE TABLE t(id INTEGER PRIMARY KEY, b); INSERT INTO t VALUES(1,x'0011223344'),(2,x''),(3,5);"), 0);
            let b = l
                .sqlite3_blob_open(db, "main", "t", "b", 1, 1)
                .expect("blob");
            let mut v = [9u8; 4];
            for (n, off) in [
                (0usize, 0i32),
                (0, 5),
                (0, 6),
                (0, -1),
                (4, 1),
                (4, 2),
                (4, -1),
                (4, i32::MAX),
                (1, 5),
            ] {
                let r = l.sqlite3_blob_read(b, &mut v[..n], off);
                let r = rc(&r);
                let w = l.sqlite3_blob_write(b, &v[..n], off);
                let w = rc(&w);
                let c = l.sqlite3_errcode(db).0;
                let m = msg(l, db);
                say(&format!("n{n}_off{off}"), format!("{r} {w} {v:?} {c} {m}"));
            }
            for row in [2, 3, 1, 9] {
                let r = l.sqlite3_blob_reopen(b, row);
                let r = rc(&r);
                let n = l.sqlite3_blob_bytes(b);
                let m = msg(l, db);
                say(&format!("reopen{row}"), format!("{r} {n} {m}"));
            }
            let r = l.sqlite3_blob_read(b, &mut v[..1], 0);
            say("read_after_failure", rc(&r));
            let r = l.sqlite3_blob_reopen(b, 1);
            say("reopen_after_failure", rc(&r));
            let r = l.sqlite3_blob_close(b);
            say("close", rc(&r));
        }
        "snprintf_sizes" => {
            use ox_sqlite::Arg;
            for n in [0usize, 1, 2, 3, 7, 8, 20] {
                let mut v = [b'#'; 24];
                l.sqlite3_snprintf(
                    Some(&mut v[..n]),
                    "%s-%lld-%s",
                    &mut [Arg::Text(c"ab"), Arg::Int(42), Arg::Text(c"\xc3\xa9z")],
                );
                say(&format!("n{n}"), format!("{:?}", &v[..n]));
            }
        }

        "deserialize_results" => {
            let img = image(l, dir);
            for flags in [0u32, 2, 4] {
                let db = open(l, ":memory:");
                say(&format!("flags{flags}"), deser(l, db, "main", &img, flags));
                say("count", q(l, db, "SELECT count(*) FROM t"));
                say("small", q(l, db, "INSERT INTO t VALUES(3,'z')"));
                say(
                    "large",
                    q(l, db, "INSERT INTO t VALUES(4,zeroblob(100000))"),
                );
                say("after", q(l, db, "SELECT count(*) FROM t"));
                say("again", deser(l, db, "main", &img, flags));
                say("count", q(l, db, "SELECT count(*) FROM t"));
                say("schema", deser(l, db, "nope", &img, flags));
                err(l, db);
                say("begin", q(l, db, "BEGIN"));
                say("read", q(l, db, "SELECT count(*) FROM t"));
                say("in_transaction", deser(l, db, "main", &img, flags));
                err(l, db);
                say("commit", q(l, db, "COMMIT"));
                say("check", q(l, db, "PRAGMA integrity_check"));
                say("garbage", deser(l, db, "main", &[7u8; 4096], flags));
                say("count", q(l, db, "SELECT count(*) FROM t"));
                let r = l.sqlite3_close(db);
                say("close", rc(&r));
            }
        }
        "deserialize_memory" => {
            let mut img = image(l, dir);
            img.resize(1 << 20, 0);
            let _ = open(l, ":memory:");
            for how in ["close", "zombie", "twice", "refused"] {
                let base = l.sqlite3_memory_used();
                for _ in 0..20 {
                    let db = open(l, ":memory:");
                    let schema = if how == "refused" { "nope" } else { "main" };
                    deser(l, db, schema, &img, 0);
                    if how == "twice" {
                        deser(l, db, schema, &img, 0);
                    }
                    if how == "zombie" {
                        let st = prep(l, db, "SELECT 1");
                        let _ = l.sqlite3_close_v2(db);
                        let _ = l.sqlite3_finalize(st);
                    } else {
                        let _ = l.sqlite3_close(db);
                    }
                }
                let grown = l.sqlite3_memory_used() - base;
                say(how, if grown > 5 << 20 { "grows" } else { "steady" });
            }
        }

        "changeset_memory" => {
            let db = open(l, ":memory:");
            assert_eq!(exec(l, db, "CREATE TABLE t(a INTEGER PRIMARY KEY, b);"), 0);
            let mut c = changeset(
                l,
                db,
                "INSERT INTO t VALUES(1,zeroblob(200000)),(2,zeroblob(200000));",
            );
            let base = l.sqlite3_memory_used();
            for _ in 0..30 {
                let it = l.sqlite3changeset_start(&mut c).expect("start");
                let r = l.sqlite3changeset_next(it);
                assert_eq!(step_rc(r), 100);
                l.sqlite3changeset_finalize(it).expect("finalize");
            }
            let grown = l.sqlite3_memory_used() - base;
            say("iterate", if grown > 2 << 20 { "grows" } else { "steady" });
            let base = l.sqlite3_memory_used();
            for _ in 0..30 {
                let mut inv = l
                    .sqlite3changeset_invert(&c)
                    .expect("invert")
                    .expect("bytes");
                let cat = l
                    .sqlite3changeset_concat(&mut c, &mut inv)
                    .expect("concat")
                    .map_or(0, |v| v.len());
                COUNT.store(inv.len() as i64 * 1_000_000 + cat as i64, Ordering::SeqCst);
            }
            say("sizes", COUNT.load(Ordering::SeqCst));
            let grown = l.sqlite3_memory_used() - base;
            say(
                "invert_concat",
                if grown > 2 << 20 { "grows" } else { "steady" },
            );
        }
        "changeset_truncated" => {
            let db = open(l, ":memory:");
            assert_eq!(exec(l, db, "CREATE TABLE t(a INTEGER PRIMARY KEY, b);"), 0);
            let c = changeset(l, db, "INSERT INTO t VALUES(1,'hello'),(2,2.5);");
            say("len", c.len());
            for n in 0..=c.len() {
                let mut part = c[..n].to_vec();
                let mut r = String::new();
                match l.sqlite3changeset_start(&mut part) {
                    Err(e) => r.push_str(&format!("{}", e.code)),
                    Ok(it) => {
                        r.push('0');
                        loop {
                            let s = l.sqlite3changeset_next(it);
                            let s = step_rc(s);
                            r.push_str(&format!(" {s}"));
                            if s != 100 {
                                break;
                            }
                        }
                        let f = l.sqlite3changeset_finalize(it);
                        r.push_str(&format!(" fin {}", rc(&f)));
                    }
                }
                let i = l.sqlite3changeset_invert(&part);
                r.push_str(&format!(" inv {}", rc(&i)));
                say(&format!("n{n}"), r);
            }
        }
        "changeset_apply_conflicts" => {
            let src = open(l, ":memory:");
            assert_eq!(exec(l, src, "CREATE TABLE t(a INTEGER PRIMARY KEY, b);"), 0);
            let mut c = changeset(l, src, "INSERT INTO t VALUES(1,'new'),(2,'two');");
            for answer in [0i32, 1, 2, 77] {
                let db = open(l, ":memory:");
                assert_eq!(
                    exec(
                        l,
                        db,
                        "CREATE TABLE t(a INTEGER PRIMARY KEY, b); INSERT INTO t VALUES(1,'old');"
                    ),
                    0
                );
                let f: Conflict = Box::new(
                    move |l: &mut Library,
                          kind: i32,
                          it: Option<Handle<sqlite3_changeset_iter>>| {
                        let (r, v) = match l.sqlite3changeset_conflict(it.unwrap(), 1) {
                            Ok(v) => (0, v),
                            Err(e) => (e.code, None),
                        };
                        let t = match v {
                            None => "none".to_string(),
                            Some(v) => match l.sqlite3_value_text(v) {
                                Some(t) => t.to_string_lossy().into_owned(),
                                None => "NULL".to_string(),
                            },
                        };
                        log(&format!("kind {kind} conflict {r} {t}"));
                        answer
                    },
                );
                let r = l.sqlite3changeset_apply(db, &mut c, None, Some(f));
                let r = rc(&r);
                let rows = q(l, db, "SELECT * FROM t ORDER BY a");
                say(
                    &format!("answer{answer}"),
                    format!("{r} {} {rows}", take_log()),
                );
                let r = l.sqlite3_close(db);
                say("close", rc(&r));
            }
        }

        "interrupt_sequence" => {
            let db = open(l, ":memory:");
            let st = prep(l, db, "SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3");
            l.sqlite3_interrupt(db);
            say("flag_idle", l.sqlite3_is_interrupted(db));
            say("first", step(l, st));
            say("flag_running", l.sqlite3_is_interrupted(db));
            let other = prep(l, db, "SELECT 4 UNION ALL SELECT 5");
            say("other", step(l, other));
            l.sqlite3_interrupt(db);
            say("flag_set", l.sqlite3_is_interrupted(db));
            say("second", step(l, st));
            say("new_while_set", q(l, db, "SELECT 6"));
            say("other", step(l, other));
            say("flag_end", l.sqlite3_is_interrupted(db));
            let r = l.sqlite3_reset(st);
            say("reset", rc(&r));
            say("again", step(l, st));
            let _ = l.sqlite3_finalize(st);
            let _ = l.sqlite3_finalize(other);
            say("after", q(l, db, "SELECT 7"));
        }
        "udf_calls_api" => {
            let db = open(l, ":memory:");
            assert_eq!(
                exec(l, db, "CREATE TABLE t(a); INSERT INTO t VALUES(1),(2);"),
                0
            );
            let f: Udf = Box::new(
                move |l: &mut Library, c: Ctx, _: &[Handle<sqlite3_value>]| {
                    let r = l.sqlite3_create_function_v2(
                        db,
                        "f_api",
                        0,
                        UTF8,
                        Some(f_plain()),
                        None,
                        None,
                    );
                    log(&format!("redefine {}", rc(&r)));
                    let r = l.sqlite3_close(db);
                    log(&format!("close {}", rc(&r)));
                    let s = q(l, db, "SELECT count(*) FROM t");
                    log(&format!("nested {s}"));
                    let s = q(l, db, "SELECT nope FROM t");
                    log(&format!("nested_error {s}"));
                    l.sqlite3_result_int(c.unwrap(), 1);
                },
            );
            l.sqlite3_create_function_v2(db, "f_api", 0, UTF8, Some(f), None, None)
                .expect("function");
            say("run", q(l, db, "SELECT f_api(), a FROM t LIMIT 1"));
            say("log", take_log());
            err(l, db);
            let r = l.sqlite3_close(db);
            say("close", rc(&r));
        }
        "commit_hook_replaces_itself" => {
            let db = open(l, ":memory:");
            l.sqlite3_commit_hook(
                db,
                Some(Box::new(move |l: &mut Library| {
                    log("first");
                    l.sqlite3_commit_hook(
                        db,
                        Some(Box::new(|_: &mut Library| {
                            log("second");
                            0
                        })),
                    );
                    0
                })),
            );
            for i in 0..3 {
                say(
                    &format!("commit{i}"),
                    exec(
                        l,
                        db,
                        "CREATE TABLE IF NOT EXISTS t(a); INSERT INTO t VALUES(1);",
                    ),
                );
                say("log", take_log());
            }
            let r = l.sqlite3_close(db);
            say("close", rc(&r));
        }
        "control_utf16_blob_as_text" => {
            let db = open(l, ":memory:");
            assert_eq!(exec(l, db, "PRAGMA encoding='UTF-16le'; CREATE TABLE t(a); INSERT INTO t VALUES(x'c3a9ff41');"), 0);
            let st = prep(l, db, "SELECT a, 'aé' FROM t");
            say("step", step(l, st));
            for i in 0..2 {
                let v = l
                    .sqlite3_column_blob(st, i)
                    .map(|b| b.to_vec())
                    .unwrap_or_default();
                say("bytes", format!("{v:?}"));
            }
            let _ = l.sqlite3_finalize(st);
        }
        _ => {
            eprintln!("unknown case {case}");
            std::process::exit(2);
        }
    }
}
