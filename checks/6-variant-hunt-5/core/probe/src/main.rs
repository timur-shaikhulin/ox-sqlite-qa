//! Callbacks, the C API's edges, time zones and memory of the runtime under
//! the engine: `core-probe orig|ox CASE`. One engine and one case per process.
//! Every case, with what its callbacks do, is written once over the trait
//! `Api`, which orig.rs and ox.rs answer call by call.
//! Databases are in memory, or a file of the process' own directory: there the
//! original's default VFS "unix" and ox-sqlite's default, which is "unix" too.
mod orig;
mod ox;

use ox_sqlite::{
    sqlite3, sqlite3_blob, sqlite3_context, sqlite3_stmt, sqlite3_str, sqlite3_value, Alloc, Handle,
};
use std::panic::{catch_unwind, panic_any, resume_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicI32, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// What a registration owns. `live()` counts those not dropped yet.
pub struct Held(pub i32);
static LIVE: AtomicI64 = AtomicI64::new(0);
impl Held {
    pub fn new(v: i32) -> Held {
        LIVE.fetch_add(1, Ordering::SeqCst);
        Held(v)
    }
    /// (a method, so that a closure that asks takes all of it, not the number)
    pub fn v(&self) -> i32 {
        self.0
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::SeqCst);
    }
}
pub fn live() -> i64 {
    LIVE.load(Ordering::SeqCst)
}

static OUT: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub fn say(what: &str, v: impl std::fmt::Display) {
    OUT.lock().unwrap().push(format!("{what}={v}"));
}
fn said() -> String {
    match OUT.lock() {
        Ok(o) => o.join("; "),
        Err(o) => o.into_inner().join("; "),
    }
}

/// Bytes as readable text of one line.
pub fn esc(b: &[u8]) -> String {
    b.escape_ascii().to_string()
}
pub fn esc16(u: &[u16]) -> String {
    let v: Vec<String> = u.iter().map(|u| format!("{u:x}")).collect();
    format!("<{}>", v.join(" "))
}

/// A pointer of either library.
#[derive(Clone, Copy)]
pub enum H {
    C(usize),
    Db(Handle<sqlite3>),
    St(Handle<sqlite3_stmt>),
    Ctx(Handle<sqlite3_context>),
    Val(Handle<sqlite3_value>),
    Blob(Handle<sqlite3_blob>),
    Str(Handle<sqlite3_str>),
    Mem(Handle<Alloc>),
}

/// A hook: the handle it is given, if any, and the other parameters as text.
pub type Cb = Box<dyn Fn(&mut dyn Api, Option<H>, &[String]) -> i32 + Send + Sync>;
pub type Fx = Box<dyn Fn(&mut dyn Api, H, &[H]) + Send + Sync>;
pub type Fin = Box<dyn Fn(&mut dyn Api, H) + Send + Sync>;
pub type Cmp = Box<dyn Fn(&mut dyn Api, &[u8], &[u8]) -> i32 + Send + Sync>;

#[derive(Clone, Copy)]
pub enum Hook {
    Update,
    Commit,
    Rollback,
    Wal,
    Preupdate,
    Trace(u32),
    Progress(i32),
    Busy,
    Authorizer,
    Collation,
    Collation16,
    Unlock,
}
impl Hook {
    pub fn name(self) -> &'static str {
        match self {
            Hook::Update => "update",
            Hook::Commit => "commit",
            Hook::Rollback => "rollback",
            Hook::Wal => "wal",
            Hook::Preupdate => "preupdate",
            Hook::Trace(_) => "trace",
            Hook::Progress(_) => "progress",
            Hook::Busy => "busy",
            Hook::Authorizer => "authorizer",
            Hook::Collation | Hook::Collation16 => "collation",
            Hook::Unlock => "unlock",
        }
    }
}

type Data<'a> = Option<&'a [u8]>;
#[derive(Clone, Copy)]
pub enum Bind<'a> {
    Text(Data<'a>),
    Text16(Data<'a>),
    Text64(Data<'a>, u8),
    Blob(Data<'a>),
    Blob64(Data<'a>),
    Zero(i32),
    Zero64(u64),
    Int(i64),
    Real(f64),
    Null,
    Value(H),
    Carray(&'a [u8], i32, i32),
}
#[derive(Clone, Copy)]
pub enum Res<'a> {
    Text(Data<'a>),
    Text64(Data<'a>, u8),
    Blob64(Data<'a>),
    Error(Data<'a>),
    Code(i32),
    TooBig,
    NoMem,
    Zero(i32),
    Zero64(u64),
    Subtype(u32),
    Int(i64),
    Real(f64),
    Null,
    Value(H),
}

pub trait Api {
    fn open(&mut self, name: &str) -> H;
    fn close(&mut self, db: H) -> i32;
    /// The code and what C puts into its last parameter.
    fn exec(&mut self, db: H, sql: &[u8], cb: Option<Cb>) -> (i32, String);
    /// The code, the statement, and how many bytes are left of `sql`.
    fn prepare(&mut self, db: H, sql: Data, wide: bool) -> (i32, Option<H>, usize);
    fn step(&mut self, st: H) -> i32;
    fn reset(&mut self, st: H) -> i32;
    fn finalize(&mut self, st: H) -> i32;
    fn clear(&mut self, st: H) -> i32;
    fn transfer(&mut self, from: H, to: H) -> i32;
    fn explain(&mut self, st: H, mode: i32) -> i32;
    fn next_stmt(&mut self, db: H, st: Option<H>) -> Option<H>;
    fn info(&mut self, db: H, what: &str) -> String;
    fn set_errmsg(&mut self, db: H, code: i32, msg: &[u8]) -> i32;
    fn interrupt(&mut self, db: H);
    fn schema(&mut self, db: H, what: &str, name: Option<&str>) -> i32;
    fn db_name(&mut self, db: H, n: i32) -> String;
    fn limit(&mut self, db: H, id: i32, v: i32) -> i32;
    fn statement(&mut self, st: H, what: &str) -> String;
    fn parameter_name(&mut self, st: H, i: i32) -> String;
    fn parameter_index(&mut self, st: H, name: &[u8]) -> i32;
    fn column(&mut self, st: H, i: i32, what: &str) -> String;
    fn value(&mut self, v: H, what: &str) -> String;
    fn value_dup(&mut self, v: H) -> Option<H>;
    fn value_free(&mut self, v: H);
    fn bind(&mut self, st: H, i: i32, v: Bind) -> i32;
    fn result(&mut self, c: H, v: Res) -> i32;
    /// The sum in the aggregate's context after this.
    fn add(&mut self, c: H, by: i64) -> Option<i64>;
    #[allow(clippy::too_many_arguments)]
    fn function(
        &mut self,
        db: H,
        name: &[u8],
        n: i32,
        enc: i32,
        f: Option<Fx>,
        s: Option<Fx>,
        e: Option<Fin>,
    ) -> i32;
    fn collation(&mut self, db: H, name: &[u8], enc: u8, f: Option<Cmp>) -> i32;
    fn overload(&mut self, db: H, name: &[u8], n: i32) -> i32;
    fn hook(&mut self, db: H, k: Hook, cb: Option<Cb>) -> i32;
    fn checkpoint(&mut self, db: H, name: Option<&str>, mode: i32) -> String;
    /// Functions of text alone.
    fn pure(&mut self, what: &str, a: &[u8], b: &[u8], n: i64) -> i64;
    fn errstr(&mut self, rc: i32) -> String;
    fn str_new(&mut self, db: Option<H>) -> Option<H>;
    fn str_do(&mut self, s: H, what: &str, b: &[u8], n: i32) -> String;
    fn memory(&mut self, what: &str, block: Option<H>, n: i64) -> Option<H>;
    fn msize(&mut self, block: H) -> u64;
    fn block_set(&mut self, block: H, n: usize, with: u8);
    fn block_is(&mut self, block: H, n: usize, with: u8) -> bool;
    fn get_table(&mut self, db: H, sql: &[u8]) -> String;
    fn metadata(&mut self, db: H, z: Option<&str>, t: &str, c: Option<&str>) -> String;
    fn blob_open(&mut self, db: H, t: &str, c: &str, row: i64, w: i32) -> Result<H, i32>;
    fn blob_read(&mut self, b: H, n: usize, at: i32) -> (i32, Vec<u8>);
    fn blob_reopen(&mut self, b: H, row: i64) -> i32;
    fn blob_bytes(&mut self, b: H) -> i32;
    fn blob_close(&mut self, b: H) -> i32;
    fn filename(&mut self, params: &[&str], ask: &[&str]) -> String;
    /// Registers fts5's function probe(), which says what its API answers.
    fn fts5_probe(&mut self, db: H) -> i32;
}

/// Runs statements; the code.
fn run(e: &mut dyn Api, db: H, sql: &str) -> i32 {
    e.exec(db, sql.as_bytes(), None).0
}
fn must(e: &mut dyn Api, db: H, sql: &str) {
    let (rc, m) = e.exec(db, sql.as_bytes(), None);
    assert_eq!(rc, 0, "{sql}: {m}");
}
fn prepared(e: &mut dyn Api, db: H, sql: &str) -> H {
    let (rc, st, _) = e.prepare(db, Some(sql.as_bytes()), false);
    assert_eq!(rc, 0, "{sql}");
    st.unwrap()
}
/// The rows left of a statement, and its error if it has one.
/// (Some codes a function may give look like a row: no more than 100.)
fn rest(e: &mut dyn Api, st: H) -> String {
    let mut out = String::new();
    for _ in 0..100 {
        match e.step(st) {
            100 => {
                let n: i32 = e.statement(st, "columns").parse().unwrap();
                let row: Vec<String> = (0..n).map(|i| e.column(st, i, "text")).collect();
                out.push_str(&format!("[{}]", row.join("|")));
            }
            101 => return out,
            rc => {
                out.push_str(&format!("err {rc}"));
                return out;
            }
        }
    }
    out.push_str(" and more");
    out
}
/// A statement's rows, or its error with the message.
fn q(e: &mut dyn Api, db: H, sql: &str) -> String {
    let (rc, st, _) = e.prepare(db, Some(sql.as_bytes()), false);
    if rc != 0 {
        return format!("err {rc} {}", e.info(db, "errmsg"));
    }
    let Some(st) = st else {
        return "nothing".into();
    };
    let mut out = rest(e, st);
    if out.contains("err ") {
        out = format!("{out} {}", e.info(db, "errmsg"));
    }
    e.finalize(st);
    out
}
fn state(e: &mut dyn Api, db: H) -> String {
    let v: Vec<String> = ["errcode", "extended", "offset", "errmsg"]
        .iter()
        .map(|w| e.info(db, w))
        .collect();
    v.join(",")
}
fn func(e: &mut dyn Api, db: H, name: &str, n: i32, f: Fx) {
    let rc = e.function(db, name.as_bytes(), n, 1, Some(f), None, None);
    assert_eq!(rc, 0, "{name}");
}

// ---------------------------------------------------------------- hooks

/// Statements that make every hook run, `round` in a table of its own.
fn stir(e: &mut dyn Api, db: H, round: i32) -> i32 {
    let mut rc = 0;
    for sql in [
        format!("CREATE TABLE t{round}(a INTEGER PRIMARY KEY, b)"),
        format!("INSERT INTO t{round} VALUES(1,'x'),(2,'y'),(3,'z')"),
        format!("BEGIN; UPDATE t{round} SET b=b||'!'; ROLLBACK"),
        format!("DELETE FROM t{round} WHERE a>1"),
        format!("SELECT * FROM t{round} ORDER BY b"),
        format!("SELECT b FROM t{round} ORDER BY b COLLATE none{round}"),
    ] {
        rc = rc * 31 % 100_003 + run(e, db, &sql);
    }
    rc
}
fn kinds() -> Vec<Hook> {
    vec![
        Hook::Update,
        Hook::Commit,
        Hook::Rollback,
        Hook::Wal,
        Hook::Preupdate,
        Hook::Trace(1 | 2 | 4),
        Hook::Progress(5),
        Hook::Authorizer,
        Hook::Collation,
        Hook::Collation16,
        Hook::Busy,
    ]
}
/// How often each number was called.
type Calls = Arc<Mutex<Vec<i32>>>;
fn counting(calls: &Calls, v: i32) -> Cb {
    let (h, calls) = (Held::new(v), calls.clone());
    Box::new(move |_, _, _| {
        let h = &h;
        calls.lock().unwrap()[h.v() as usize] += 1;
        0
    })
}

/// A hook replaced, removed, set again, and there when the connection closes:
/// which of them ran, and which are still alive.
fn hooks_replaced(e: &mut dyn Api) {
    for k in kinds() {
        let calls: Calls = Arc::new(Mutex::new(vec![0; 4]));
        let db = e.open("t.db");
        q(e, db, "PRAGMA journal_mode=wal");
        let mut line = Vec::new();
        for (round, set) in [Some(1), Some(2), None, Some(3)].into_iter().enumerate() {
            let rc = e.hook(db, k, set.map(|v| counting(&calls, v)));
            let ran = stir(e, db, round as i32);
            line.push(format!("{rc},{ran},live {}", live()));
        }
        for round in 0..4 {
            run(e, db, &format!("DROP TABLE IF EXISTS t{round}"));
        }
        let rc = e.close(db);
        let calls = calls.lock().unwrap().clone();
        say(
            k.name(),
            format!("{} closed {rc},live {} {calls:?}", line.join(" "), live()),
        );
    }
}

/// A hook that, on its second call, puts another in its place or removes itself,
/// and uses what belongs to it afterwards.
fn hook_changes_itself(e: &mut dyn Api, by_another: bool) {
    for k in kinds() {
        if matches!(k, Hook::Commit | Hook::Preupdate | Hook::Busy) {
            continue;
        }
        let calls: Calls = Arc::new(Mutex::new(vec![0; 4]));
        let db = e.open("t.db");
        q(e, db, "PRAGMA journal_mode=wal");
        let (h, mine) = (Held::new(1), calls.clone());
        let next = calls.clone();
        let rc = e.hook(
            db,
            k,
            Some(Box::new(move |e, _, _| {
                let n = {
                    let mut c = mine.lock().unwrap();
                    c[1] += 1;
                    c[1]
                };
                if n == 2 {
                    let new = if by_another {
                        Some(counting(&next, 2))
                    } else {
                        None
                    };
                    let rc = e.hook(db, k, new);
                    mine.lock().unwrap()[3] += rc * 1000 + h.v();
                }
                0
            })),
        );
        let ran = (stir(e, db, 0), stir(e, db, 1));
        let alive = live();
        for round in 0..2 {
            run(e, db, &format!("DROP TABLE IF EXISTS t{round}"));
        }
        let closed = e.close(db);
        let calls = calls.lock().unwrap().clone();
        say(
            k.name(),
            format!(
                "{rc} {ran:?} live {alive} closed {closed},live {} {calls:?}",
                live()
            ),
        );
    }
}

/// What each hook is given.
fn hook_parameters(e: &mut dyn Api) {
    for k in kinds() {
        let db = e.open("t.db");
        q(e, db, "PRAGMA journal_mode=wal");
        run(e, db, "CREATE TABLE r(a TEXT PRIMARY KEY, b) WITHOUT ROWID");
        let calls = AtomicI32::new(0);
        e.hook(
            db,
            k,
            Some(Box::new(move |e, about, a| {
                // (the first ones: the progress handler and the authorizer run often)
                if calls.fetch_add(1, Ordering::SeqCst) < 40 {
                    let sql = match (k, about) {
                        (Hook::Trace(_), Some(st)) => e.statement(st, "expanded"),
                        _ => String::new(),
                    };
                    say(k.name(), format!("{} {sql}", a.join(",")));
                }
                0
            })),
        );
        if !matches!(k, Hook::Progress(_)) {
            stir(e, db, 0);
            run(
                e,
                db,
                "INSERT INTO r VALUES('p',1); REPLACE INTO r VALUES('p',2)",
            );
            run(e, db, "INSERT INTO t0 VALUES(9,x'00ff'),(10,1.5),(11,NULL)");
            run(
                e,
                db,
                "REPLACE INTO t0 VALUES(9,'new'); UPDATE t0 SET a=20 WHERE a=10",
            );
            run(e, db, "DELETE FROM t0; ATTACH ':memory:' AS o; CREATE TABLE o.s(x); INSERT INTO o.s VALUES(1); DETACH o");
        }
        e.hook(db, k, None);
        run(e, db, "DROP TABLE t0; DROP TABLE r");
        e.close(db);
    }
}

/// Reads the connection's counters while a statement changes rows.
fn hook_reads_counters(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(e, db, "CREATE TABLE t(a INTEGER PRIMARY KEY, b); CREATE TABLE u(x); CREATE TRIGGER g AFTER INSERT ON t BEGIN INSERT INTO u VALUES(new.a),(new.a+1); END");
    e.hook(
        db,
        Hook::Update,
        Some(Box::new(move |e, _, a| {
            let v: Vec<String> = ["rowid", "changes", "total", "autocommit"]
                .iter()
                .map(|w| e.info(db, w))
                .collect();
            say("in hook", format!("{} {}", a.join(","), v.join(",")));
            0
        })),
    );
    run(e, db, "INSERT INTO t VALUES(5,1),(7,2)");
    run(e, db, "UPDATE t SET b=b+1");
    say("after", e.info(db, "changes"));
    say("close", e.close(db));
}

fn answers(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(
        e,
        db,
        "CREATE TABLE t(a INTEGER PRIMARY KEY, b UNIQUE); INSERT INTO t VALUES(1,'x'),(2,'y')",
    );
    // a commit hook that refuses, in every way to commit
    e.hook(db, Hook::Commit, Some(Box::new(|_, _, _| 1)));
    e.hook(
        db,
        Hook::Rollback,
        Some(Box::new(|_, _, _| {
            say("rolled back", "");
            0
        })),
    );
    for sql in [
        "INSERT INTO t VALUES(3,'z')",
        "BEGIN; INSERT INTO t VALUES(4,'z'); COMMIT",
        "INSERT INTO t VALUES(5,'x')",
        "BEGIN; SAVEPOINT s; INSERT INTO t VALUES(6,'q'); RELEASE s; END",
        "BEGIN; SELECT 1; COMMIT",
    ] {
        say(sql, run(e, db, sql));
        say("state", state(e, db));
        say("autocommit", e.info(db, "autocommit"));
    }
    e.hook(db, Hook::Commit, None);
    say("rows", q(e, db, "SELECT count(*) FROM t"));
    // a progress handler that stops the statement
    e.hook(db, Hook::Progress(1), Some(Box::new(|_, _, _| 1)));
    say("progress", q(e, db, "SELECT count(*) FROM t"));
    say("write", run(e, db, "INSERT INTO t VALUES(9,'i')"));
    e.hook(db, Hook::Progress(0), Some(Box::new(|_, _, _| 1)));
    say("progress 0", q(e, db, "SELECT count(*) FROM t"));
    // the authorizer: 1 refuses, 2 ignores, the rest is an error of its own
    for v in [1, 2, 3, -1, 100] {
        e.hook(
            db,
            Hook::Authorizer,
            Some(Box::new(move |_, _, a| if a[0] == "20" { v } else { 0 })),
        );
        say("read", format!("{v} {}", q(e, db, "SELECT a, b FROM t")));
        e.hook(
            db,
            Hook::Authorizer,
            Some(Box::new(move |_, _, a| if a[0] == "31" { v } else { 0 })),
        );
        say(
            "function",
            format!("{v} {}", q(e, db, "SELECT upper(b), a FROM t")),
        );
        e.hook(
            db,
            Hook::Authorizer,
            Some(Box::new(move |_, _, a| if a[0] == "9" { v } else { 0 })),
        );
        say(
            "delete",
            format!("{v} {}", q(e, db, "DELETE FROM t WHERE a=99")),
        );
    }
    say("close", e.close(db));
}

/// A statement prepared before an authorizer that refuses it.
fn authorizer_after_prepare(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(e, db, "CREATE TABLE t(a); INSERT INTO t VALUES(1),(2)");
    let st = prepared(e, db, "SELECT a FROM t");
    say("row", e.step(st));
    let deny: Cb = Box::new(|_, _, a| i32::from(a[0] == "20"));
    say("set", e.hook(db, Hook::Authorizer, Some(deny)));
    say("same run", rest(e, st));
    say("reset", e.reset(st));
    say("next run", rest(e, st));
    say("state", state(e, db));
    e.reset(st);
    say("removed", e.hook(db, Hook::Authorizer, None));
    say("last run", rest(e, st));
    e.finalize(st);
    say("close", e.close(db));
}

fn collation_needed(e: &mut dyn Api) {
    for wide in [false, true] {
        let db = e.open(":memory:");
        must(
            e,
            db,
            "CREATE TABLE t(a); INSERT INTO t VALUES('b'),('C'),('a')",
        );
        let k = if wide {
            Hook::Collation16
        } else {
            Hook::Collation
        };
        e.hook(
            db,
            k,
            Some(Box::new(move |e, h, a| {
                say("needed", a.join(","));
                // (two known names; the other stays unknown)
                if a[1] == "back" || a[1] == esc16(&[98, 97, 99, 107]) {
                    let held = Held::new(0);
                    let f: Cmp = Box::new(move |_, a, b| {
                        let _ = &held;
                        b.cmp(a) as i32
                    });
                    say("made", e.collation(h.unwrap(), b"back", 1, Some(f)));
                }
                0
            })),
        );
        say("back", q(e, db, "SELECT a FROM t ORDER BY a COLLATE back"));
        say("again", q(e, db, "SELECT a FROM t ORDER BY a COLLATE BACK"));
        say(
            "other",
            q(e, db, "SELECT a FROM t ORDER BY a COLLATE other"),
        );
        say(
            "index",
            run(e, db, "CREATE INDEX i ON t(a COLLATE \"st\u{e9}\")"),
        );
        say("text", e.info(db, "errmsg"));
        e.hook(db, k, None);
        say("none", q(e, db, "SELECT a FROM t ORDER BY a COLLATE more"));
        say("live", live());
        say("close", format!("{},{}", e.close(db), live()));
    }
}

/// Two connections to one file: how often the handler is asked, and what it may do.
fn busy(e: &mut dyn Api) {
    let (a, b) = (e.open("t.db"), e.open("t.db"));
    must(e, a, "CREATE TABLE t(x)");
    must(e, a, "BEGIN IMMEDIATE; INSERT INTO t VALUES(1)");
    e.hook(
        b,
        Hook::Busy,
        Some(Box::new(|_, _, a| {
            say("asked", &a[0]);
            i32::from(a[0] != "3")
        })),
    );
    say("given up", run(e, b, "BEGIN IMMEDIATE"));
    say("state", state(e, b));
    say("again", run(e, b, "INSERT INTO t VALUES(2)"));
    // the handler itself ends what is in the way
    e.hook(
        b,
        Hook::Busy,
        Some(Box::new(move |e, _, x| {
            say("asked", &x[0]);
            if x[0] == "1" {
                say("commit", run(e, a, "COMMIT"));
            }
            1
        })),
    );
    say("waited", run(e, b, "INSERT INTO t VALUES(3)"));
    say("rows", q(e, a, "SELECT x FROM t"));
    // the commit waits for a reader, whom the handler ends
    must(e, a, "BEGIN");
    say("reader", q(e, a, "SELECT count(*) FROM t"));
    e.hook(
        b,
        Hook::Busy,
        Some(Box::new(move |e, _, x| {
            say("asked", &x[0]);
            if x[0] == "2" {
                say("end", run(e, a, "END"));
            }
            1
        })),
    );
    say("writer", run(e, b, "INSERT INTO t VALUES(4)"));
    say("rows", q(e, a, "SELECT x FROM t"));
    say(
        "close",
        format!("{},{},live {}", e.close(b), e.close(a), live()),
    );
}

fn wal(e: &mut dyn Api) {
    let db = e.open("t.db");
    say("mode", q(e, db, "PRAGMA journal_mode=wal"));
    e.hook(
        db,
        Hook::Wal,
        Some(Box::new(|e, h, a| {
            say("wal", a.join(","));
            say("in hook", e.checkpoint(h.unwrap(), Some("main"), 0));
            0
        })),
    );
    must(
        e,
        db,
        "CREATE TABLE t(x); INSERT INTO t VALUES(zeroblob(9000))",
    );
    e.hook(db, Hook::Wal, Some(Box::new(|_, _, _| 7)));
    say("refused", run(e, db, "INSERT INTO t VALUES(2)"));
    say("state", state(e, db));
    say("rows", q(e, db, "SELECT count(*) FROM t"));
    // (sets the hook too: ours is gone)
    say("pragma", q(e, db, "PRAGMA wal_autocheckpoint=1"));
    say("write", run(e, db, "INSERT INTO t VALUES(3)"));
    say("live", live());
    for (name, mode) in [
        (None, 0),
        (Some("main"), 3),
        (Some("nosuch"), 0),
        (Some("main"), 4),
        (Some("main"), -1),
        (Some("main"), -2),
        (Some(""), 0),
    ] {
        say(
            "checkpoint",
            format!("{mode}:{}", e.checkpoint(db, name, mode)),
        );
        say("state", state(e, db));
    }
    say("close", e.close(db));
}

fn unlock_notify(e: &mut dyn Api) {
    let name = "file:shared?mode=memory&cache=shared";
    let (a, b) = (e.open(name), e.open(name));
    must(e, a, "CREATE TABLE t(x)");
    let tell = |v: i32| -> Option<Cb> {
        let h = Held::new(v);
        Some(Box::new(move |_, _, _| {
            say("told", h.v());
            0
        }))
    };
    say("nothing in the way", e.hook(b, Hook::Unlock, tell(1)));

    must(e, a, "BEGIN; INSERT INTO t VALUES(1)");
    say("locked", q(e, b, "SELECT * FROM t"));
    say("extended", e.info(b, "extended"));
    say("ask", e.hook(b, Hook::Unlock, tell(2)));
    say("instead", e.hook(b, Hook::Unlock, tell(3)));
    say("commit", run(e, a, "COMMIT"));
    say("free", q(e, b, "SELECT * FROM t"));
    must(e, a, "BEGIN; INSERT INTO t VALUES(2)");
    say("locked", q(e, b, "SELECT * FROM t"));
    say("ask", e.hook(b, Hook::Unlock, tell(4)));
    say("not any more", e.hook(b, Hook::Unlock, None));
    say("commit", run(e, a, "COMMIT"));
    must(e, a, "BEGIN; INSERT INTO t VALUES(3)");
    must(e, b, "BEGIN");
    say("locked", q(e, b, "SELECT * FROM t"));
    say("ask", e.hook(b, Hook::Unlock, tell(5)));
    say("deadlock", {
        run(e, a, "PRAGMA read_uncommitted=0");
        e.hook(a, Hook::Unlock, tell(6))
    });
    say("rollback", run(e, a, "ROLLBACK"));
    say(
        "close",
        format!("{},{},live {}", e.close(b), e.close(a), live()),
    );
}

fn trace(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(e, db, "CREATE TABLE t(a,b); CREATE TRIGGER g AFTER INSERT ON t BEGIN SELECT 1; UPDATE t SET b=1; END");
    for mask in [1u32, 2, 4, 8, 15, 0, 16] {
        let rc = e.hook(
            db,
            Hook::Trace(mask),
            Some(Box::new(move |e, about, a| {
                let more = match (a[0].as_str(), about) {
                    ("8", _) => "close".to_string(),
                    (_, Some(st)) => format!(
                        "{} {} {} {}",
                        e.statement(st, "expanded"),
                        e.statement(st, "busy"),
                        e.statement(st, "data"),
                        e.parameter_name(st, 1)
                    ),
                    _ => "?".to_string(),
                };
                say("event", format!("{mask}:{},{more}", a.join(",")));
                // (what the callback answers is not used)
                9
            })),
        );
        say("set", rc);
        let st = prepared(e, db, "INSERT INTO t VALUES(:one, ?2) -- end");
        e.bind(st, 1, Bind::Text(Some(b"it's\0hidden")));
        e.bind(st, 2, Bind::Blob(Some(b"\x01\xff")));
        say("run", rest(e, st));
        e.finalize(st);
        say(
            "rows",
            q(e, db, "SELECT count(*) FROM t UNION ALL SELECT 5"),
        );
        say("error", q(e, db, "SELECT abs(-9223372036854775808)"));
    }
    let last: Cb = Box::new(|_, _, a| {
        say("last event", &a[0]);
        0
    });
    e.hook(db, Hook::Trace(8), Some(last));
    let st = prepared(e, db, "SELECT 1");
    say("close", e.close(db));
    e.finalize(st);
    say("close", format!("{},live {}", e.close(db), live()));
}

// ---------------------------------------------------------------- callbacks that call the API

fn nested_function(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(
        e,
        db,
        "CREATE TABLE t(a INTEGER PRIMARY KEY, b); INSERT INTO t VALUES(1,'x'),(2,'y'),(3,'z')",
    );
    // f(n) runs SELECT f(n-1) on the same connection
    func(
        e,
        db,
        "f",
        1,
        Box::new(move |e, c, v| {
            let n: i64 = e.value(v[0], "int64").parse().unwrap();
            if n == 0 {
                e.result(c, Res::Text(Some(b"end")));
                return;
            }
            let r = q(
                e,
                db,
                &format!("SELECT f({}), (SELECT b FROM t WHERE a={n})", n - 1),
            );
            e.result(c, Res::Text(Some(r.as_bytes())));
        }),
    );
    say("depth 3", q(e, db, "SELECT f(3)"));
    let deep = q(e, db, "SELECT length(f(25))");
    say("depth 25", deep);
    // a query that changes the table it is in
    func(
        e,
        db,
        "ins",
        1,
        Box::new(move |e, c, v| {
            let n = e.value(v[0], "text");
            let rc = run(e, db, &format!("INSERT INTO t VALUES(NULL,'n{n}')"));
            let rc = rc * 1000 + run(e, db, "UPDATE t SET b=b||'+' WHERE a=2");
            e.result(c, Res::Int(rc as i64));
        }),
    );
    say(
        "insert",
        q(e, db, "SELECT a, ins(a) FROM t WHERE a<=3 ORDER BY a"),
    );
    say("rows", q(e, db, "SELECT * FROM t"));
    // transactions and the schema from inside a statement
    for sql in [
        "BEGIN",
        "COMMIT",
        "ROLLBACK",
        "VACUUM",
        "DROP TABLE t",
        "CREATE TABLE n1(x)",
        "PRAGMA journal_mode=off",
        "SAVEPOINT s; RELEASE s",
        "ATTACH ':memory:' AS z",
        "DETACH z",
        "syntax error",
    ] {
        func(
            e,
            db,
            "in_it",
            0,
            Box::new(move |e, c, _| {
                let (rc, m) = e.exec(db, sql.as_bytes(), None);
                let r = format!("{rc} {m} {}", e.info(db, "autocommit"));
                e.result(c, Res::Text(Some(r.as_bytes())));
            }),
        );
        let r = q(e, db, "SELECT in_it(), count(*) FROM t");
        say(sql, r);
        say(
            "state",
            format!("{} {}", state(e, db), e.info(db, "autocommit")),
        );
        run(e, db, "ROLLBACK");
    }
    say("check", q(e, db, "PRAGMA integrity_check"));
    say("close", format!("{},live {}", e.close(db), live()));
}

/// Registrations and the connection changed by what they are running.
fn function_changes_itself(e: &mut dyn Api) {
    let db = e.open(":memory:");
    for (what, name) in [(0, "gone"), (1, "other"), (2, "closed"), (3, "wide")] {
        let h = Held::new(what);
        let f: Fx = Box::new(move |e, c, _| {
            let rc = match h.v() {
                0 => e.function(db, b"gone", 0, 1, None, None, None),
                1 => {
                    let h = Held::new(9);
                    let f: Fx = Box::new(move |e, c, _| {
                        e.result(c, Res::Int(h.v() as i64));
                    });
                    e.function(db, b"other", 0, 1, Some(f), None, None)
                }
                2 => e.close(db),
                _ => {
                    // (another number of parameters: another function)
                    let f: Fx = Box::new(|e, c, _| {
                        e.result(c, Res::Int(8));
                    });
                    e.function(db, b"wide", 1, 1, Some(f), None, None)
                }
            };
            let r = format!("{rc} {} {}", e.info(db, "errmsg"), h.v());
            e.result(c, Res::Text(Some(r.as_bytes())));
        });
        let sql = format!("SELECT {name}()");
        say(
            "made",
            e.function(db, name.as_bytes(), 0, 1, Some(f), None, None),
        );
        say(name, q(e, db, &sql));
        say("live", live());
        say("again", q(e, db, &sql));
        say(
            "removed",
            e.function(db, name.as_bytes(), 0, 1, None, None, None),
        );
        say("live", live());
        say("then", q(e, db, &sql));
    }
    say("wide(1)", q(e, db, "SELECT wide(1)"));
    say("close", format!("{},live {}", e.close(db), live()));
}

fn collation_with_api(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(e, db, "CREATE TABLE t(a); INSERT INTO t VALUES('b'),('c'),('a'),('d'); CREATE TABLE r(k PRIMARY KEY, v); INSERT INTO r VALUES('a',3),('b',1),('c',4),('d',2)");
    let h = Held::new(1);
    let f: Cmp = Box::new(move |e, a, b| {
        let of = |e: &mut dyn Api, x: &[u8]| {
            let sql = format!("SELECT v FROM r WHERE k='{}'", esc(x));
            q(e, db, &sql)
        };
        let (x, y) = (of(e, a), of(e, b));
        let _ = &h;
        x.cmp(&y) as i32
    });
    say("made", e.collation(db, b"ranked", 1, Some(f)));
    say(
        "sorted",
        q(e, db, "SELECT a FROM t ORDER BY a COLLATE ranked"),
    );
    say("index", run(e, db, "CREATE INDEX i ON t(a COLLATE ranked)"));
    say(
        "max",
        q(
            e,
            db,
            "SELECT max(a COLLATE ranked), min(a COLLATE ranked) FROM t",
        ),
    );
    // changed while a statement that uses it is open
    let st = prepared(e, db, "SELECT a FROM t ORDER BY a COLLATE ranked");
    say("row", e.step(st));
    let f: Cmp = Box::new(|_, a, b| a.cmp(b) as i32);
    say("busy", e.collation(db, b"ranked", 1, Some(f)));
    say("state", state(e, db));
    say("rest", rest(e, st));
    e.reset(st);
    let f: Cmp = Box::new(|_, a, b| (a.cmp(b) as i32) << 30);
    say("replaced", e.collation(db, b"ranked", 1, Some(f)));
    say("live", live());
    say("new order", rest(e, st));
    say("check", q(e, db, "PRAGMA integrity_check"));
    e.finalize(st);
    say("close", format!("{},live {}", e.close(db), live()));
}

/// What a collation is given for each of its encodings, in a database of each.
fn collation_bytes(e: &mut dyn Api) {
    for of in ["UTF-8", "UTF-16le", "UTF-16be"] {
        for enc in [1u8, 2, 3, 4, 8] {
            let db = e.open(":memory:");
            must(e, db, &format!("PRAGMA encoding='{of}'"));
            must(
                e,
                db,
                "CREATE TABLE t(a); INSERT INTO t VALUES('b\u{e9}'),(''),('\u{1d11e}')",
            );
            let f: Cmp = Box::new(|_, a, b| {
                say("bytes", format!("{},{}", esc(a), esc(b)));
                a.cmp(b) as i32
            });
            say(of, format!("{enc}:{}", e.collation(db, b"c", enc, Some(f))));
            say(
                "sorted",
                q(e, db, "SELECT hex(a) FROM t ORDER BY a COLLATE c"),
            );
            say(
                "invalid",
                q(
                    e,
                    db,
                    "SELECT CAST(x'61ff80' AS TEXT)=CAST(x'eda080' AS TEXT) COLLATE c",
                ),
            );
            e.close(db);
        }
    }
}

fn exec_callback(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(
        e,
        db,
        "CREATE TABLE t(a, b); INSERT INTO t VALUES(1,'x'),(2,NULL),(3,x'0061')",
    );
    let row: Cb = Box::new(|_, _, a| {
        say("row", a.join("|"));
        0
    });
    let r = e.exec(
        db,
        b"SELECT a, b AS \"b c\" FROM t; SELECT 1 WHERE 0; ; SELECT count(*) FROM t; -- end",
        Some(row),
    );
    say("all", format!("{r:?}"));
    // other statements from inside, on the same table
    let nested: Cb = Box::new(move |e, _, a| {
        let one: Cb = Box::new(|_, _, a| {
            say("inner", a.join("|"));
            0
        });
        let r = e.exec(
            db,
            b"INSERT INTO t VALUES(9,9); SELECT max(rowid) FROM t",
            Some(one),
        );
        say(&a[0], format!("{r:?}"));
        0
    });
    let r = e.exec(db, b"SELECT a FROM t WHERE rowid<=3", Some(nested));
    say("nested", format!("{r:?}"));
    // one that stops
    for with in [1, -1, 5] {
        let left = AtomicI32::new(2);
        let stop: Cb = Box::new(move |_, _, _| {
            if left.fetch_sub(1, Ordering::SeqCst) == 1 {
                with
            } else {
                0
            }
        });
        let r = e.exec(
            db,
            b"INSERT INTO t VALUES('in',0); SELECT a FROM t; INSERT INTO t VALUES('never',0)",
            Some(stop),
        );
        say("stopped", format!("{r:?}"));
        say("state", state(e, db));
    }
    // one that removes the table it reads, and closes the connection
    let drop_it: Cb = Box::new(move |e, _, _| {
        let r = e.exec(db, b"DROP TABLE t", None);
        say("drop", format!("{r:?}"));
        say("close", e.close(db));
        0
    });
    let r = e.exec(
        db,
        b"SELECT 1 FROM t LIMIT 1; SELECT count(*) FROM t",
        Some(drop_it),
    );
    say("outer", format!("{r:?}"));
    let r = e.exec(db, b"SELECT 1; SELECT nosuch; SELECT 2", None);
    say("error", format!("{r:?}"));
    let r = e.exec(db, b"SELECT count(*) FROM t WHERE a='never'\0garbage", None);
    say("nul", format!("{r:?}"));
    let r = e.exec(db, b"\xff\xfe", None);
    say("invalid", format!("{r:?}"));
    say("close", format!("{},live {}", e.close(db), live()));
}

fn aggregates(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(
        e,
        db,
        "CREATE TABLE t(a, g); INSERT INTO t VALUES(1,1),(2,1),(3,2),(-1,3),(4,3),(NULL,4)",
    );
    let step: Fx = Box::new(move |e, c, v| {
        let n: i64 = e.value(v[0], "int64").parse().unwrap();
        if n == -1 {
            e.result(c, Res::Error(Some(b"minus one")));
            return;
        }
        let sum = e.add(c, n);
        // (a query from inside a step, on the table the step is for)
        let r = q(e, db, "SELECT count(*) FROM t");
        say("step", format!("{sum:?} {r}"));
    });
    let end: Fin = Box::new(move |e, c| {
        let sum = e.add(c, 0);
        let r = q(e, db, "SELECT max(a) FROM t");
        say("end", format!("{sum:?} {r}"));
        match sum {
            Some(v) => e.result(c, Res::Int(v)),
            None => e.result(c, Res::Null),
        };
    });
    say(
        "made",
        e.function(db, b"agg", 1, 1, None, Some(step), Some(end)),
    );
    for sql in [
        "SELECT agg(a) FROM t WHERE g=1",
        "SELECT agg(a) FROM t WHERE 0",
        "SELECT g, agg(a) FROM t WHERE g IN (1,2) GROUP BY g",
        "SELECT g, agg(a) FROM t GROUP BY g",
        "SELECT agg(DISTINCT a) FROM t WHERE g=1",
        "SELECT agg(a) FILTER (WHERE a>1) FROM t WHERE g<3",
        "SELECT agg(a) OVER (ORDER BY a) FROM t",
        "SELECT agg(1), agg(2) FROM t WHERE g=2",
    ] {
        say(sql, q(e, db, sql));
    }
    // left before its end: the end is called all the same
    let st = prepared(e, db, "SELECT g, agg(a) FROM t WHERE g<3 GROUP BY g");
    say("row", e.step(st));
    say("finalize", e.finalize(st));
    say("close", format!("{},live {}", e.close(db), live()));
}

fn fts5_extension(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(e, db, "CREATE VIRTUAL TABLE f USING fts5(a, b); INSERT INTO f VALUES('one two one','two'),('two','one three'),('','one')");
    say("made", e.fts5_probe(db));
    say("asked", q(e, db, "SELECT probe(f) FROM f('one AND two')"));
    say("live", live());
    say(
        "phrase",
        q(e, db, "SELECT probe(f) FROM f('a: \"two one\"')"),
    );
    say("live", live());
    say("close", format!("{},live {}", e.close(db), live()));
}

/// Interrupts from inside and outside of a statement.
fn interrupts(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(e, db, "CREATE TABLE t(a); INSERT INTO t VALUES(1),(2),(3)");
    func(
        e,
        db,
        "stop",
        1,
        Box::new(move |e, c, v| {
            if e.value(v[0], "int") == "2" {
                e.interrupt(db);
            }
            say("in it", e.info(db, "interrupted"));
            let r = q(e, db, "SELECT count(*) FROM t");
            say("nested", r);
            e.result(c, Res::Value(v[0]));
        }),
    );
    say("rows", q(e, db, "SELECT stop(a) FROM t"));
    say("after", e.info(db, "interrupted"));
    e.interrupt(db);
    say("idle", e.info(db, "interrupted"));
    say("next", q(e, db, "SELECT count(*) FROM t"));
    let st = prepared(e, db, "SELECT a FROM t");
    say("row", e.step(st));
    e.interrupt(db);
    say("open", e.info(db, "interrupted"));
    say("other", q(e, db, "SELECT 1"));
    say("rest", rest(e, st));
    say("reset", e.reset(st));
    say("again", rest(e, st));
    e.finalize(st);
    say("close", e.close(db));
}

// ---------------------------------------------------------------- panics

const PAYLOAD: u32 = 77;

/// A callback that panics. A C program has no panics, so the original's column
/// is what ox-sqlite promises: the caller gets its own payload back, later
/// calls fail with SQLITE_INTERNAL, dropping the library frees the closures,
/// and the file is as after a crash, free for others.
fn panic_expected(kind: &str) -> String {
    // (a WAL's hook and the end of a trace come after the commit)
    let rows = if kind == "wal" || kind == "profile" {
        2
    } else {
        1
    };
    format!("payload 77; after 2 2; live 0; rows [{rows}] ok [ok] write 0")
}
fn panic_in(new: fn() -> Box<dyn Api>, kind: &str) -> String {
    let mut out = Vec::new();
    {
        let mut lib = new();
        let e = lib.as_mut();
        let db = e.open("t.db");
        if kind == "wal" {
            q(e, db, "PRAGMA journal_mode=wal");
        }
        must(e, db, "CREATE TABLE t(a); INSERT INTO t VALUES('x')");
        let other = if kind == "busy" {
            let o = e.open("t.db");
            must(e, o, "BEGIN IMMEDIATE");
            Some(o)
        } else {
            None
        };
        let h = Held::new(1);
        let cb: Cb = Box::new(move |_, _, _| {
            let _ = &h;
            panic_any(PAYLOAD)
        });
        let mut sql = "INSERT INTO t VALUES('y')";
        let hook = match kind {
            "update" => Some(Hook::Update),
            "commit" => Some(Hook::Commit),
            "rollback" => {
                sql = "BEGIN; INSERT INTO t VALUES('y'); ROLLBACK";
                Some(Hook::Rollback)
            }
            "wal" => Some(Hook::Wal),
            "preupdate" => Some(Hook::Preupdate),
            "trace" => Some(Hook::Trace(1)),
            "profile" => Some(Hook::Trace(2)),
            "progress" => {
                sql = "BEGIN; INSERT INTO t VALUES('y'); SELECT count(*) FROM t";
                Some(Hook::Progress(1))
            }
            "busy" => Some(Hook::Busy),
            "authorizer" => Some(Hook::Authorizer),
            "collation_needed" => {
                sql = "BEGIN; INSERT INTO t VALUES('y'); SELECT a FROM t ORDER BY a COLLATE c";
                Some(Hook::Collation)
            }
            _ => None,
        };
        let mut row = None;
        match hook {
            Some(k) => {
                e.hook(db, k, Some(cb));
            }
            None => {
                let f = move |e: &mut dyn Api| {
                    cb(e, None, &[]);
                };
                sql = "BEGIN; INSERT INTO t VALUES('y'); SELECT f(a) FROM t";
                match kind {
                    "function" => {
                        func(e, db, "f", 1, Box::new(move |e, _, _| f(e)));
                    }
                    "step" => {
                        let end: Fin = Box::new(|_, _| ());
                        let step: Fx = Box::new(move |e, _, _| f(e));
                        e.function(db, b"f", 1, 1, None, Some(step), Some(end));
                    }
                    "final" => {
                        let end: Fin = Box::new(move |e, _| f(e));
                        let step: Fx = Box::new(|_, _, _| ());
                        e.function(db, b"f", 1, 1, None, Some(step), Some(end));
                    }
                    "compare" => {
                        let c: Cmp = Box::new(move |e, _, _| {
                            f(e);
                            0
                        });
                        e.collation(db, b"c", 1, Some(c));
                        sql = "BEGIN; INSERT INTO t VALUES('y'); SELECT a FROM t ORDER BY a COLLATE c";
                    }
                    "nested" => {
                        // (inside a statement inside a function)
                        func(e, db, "g", 1, Box::new(move |e, _, _| f(e)));
                        func(
                            e,
                            db,
                            "f",
                            1,
                            Box::new(move |e, c, _| {
                                q(e, db, "SELECT g(1)");
                                e.result(c, Res::Null);
                            }),
                        );
                    }
                    "exec" => {
                        sql = "BEGIN; INSERT INTO t VALUES('y'); SELECT a FROM t";
                        row = Some(
                            Box::new(move |e: &mut dyn Api, _: Option<H>, _: &[String]| {
                                f(e);
                                0
                            }) as Cb,
                        );
                    }
                    _ => {
                        unknown(kind);
                    }
                }
            }
        }
        let r = catch_unwind(AssertUnwindSafe(|| e.exec(db, sql.as_bytes(), row)));
        match r {
            Ok(r) => out.push(format!("no panic {r:?}")),
            Err(p) => match p.downcast_ref::<u32>() {
                Some(v) => out.push(format!("payload {v}")),
                None => out.push(format!("payload '{}'", panic_text(p.as_ref()))),
            },
        }
        let r = catch_unwind(AssertUnwindSafe(|| {
            (run(e, db, "SELECT 1"), run(e, other.unwrap_or(db), "END"))
        }));
        match r {
            Ok((a, b)) => out.push(format!("after {a} {b}")),
            Err(p) => out.push(format!("after: panic {}", panic_text(p.as_ref()))),
        }
    }
    out.push(format!("live {}", live()));
    let mut lib = new();
    let e = lib.as_mut();
    let db = e.open("t.db");
    let rows = q(e, db, "SELECT count(*) FROM t");
    let ok = q(e, db, "PRAGMA integrity_check");
    let write = run(e, db, "INSERT INTO t VALUES('z')");
    out.push(format!("rows {rows} ok {ok} write {write}"));
    e.close(db);
    out.join("; ")
}

// ---------------------------------------------------------------- the API's edges

const VALUES: [Data; 11] = [
    None,
    Some(b""),
    Some(b"abc"),
    Some(b"a\0bc"),
    Some(b"abc\0"),
    Some(b"\xff\xfe\x41\x00"),
    Some(b"\xef\xbb\xbfx"),
    Some(b"\xf0\x9d\x84\x9e\xc3\xa9"),
    Some(b"\xed\xa0\x80\xc0\x80\xf8\x88"),
    Some(b"\x34\xd8\x1e\xdd\x00\x00\x61"),
    Some(b"\x34\xd8"),
];
fn bindings(e: &mut dyn Api) {
    for of in ["UTF-8", "UTF-16le"] {
        let db = e.open(":memory:");
        must(e, db, &format!("PRAGMA encoding='{of}'"));
        let st = prepared(e, db, "SELECT typeof(?1), length(?1), octet_length(?1), hex(?1), hex(?1||''), quote(?1), ?1='abc'");
        for (i, v) in VALUES.into_iter().enumerate() {
            for (name, b) in [
                ("text", Bind::Text(v)),
                ("text16", Bind::Text16(v)),
                ("blob", Bind::Blob(v)),
                ("blob64", Bind::Blob64(v)),
                ("enc1", Bind::Text64(v, 1)),
                ("enc2", Bind::Text64(v, 2)),
                ("enc3", Bind::Text64(v, 3)),
                ("enc4", Bind::Text64(v, 4)),
            ] {
                let rc = e.bind(st, 1, b);
                let r = rest(e, st);
                say(name, format!("{of},{i}:{rc} {r}"));
                e.reset(st);
            }
        }
        e.finalize(st);
        e.close(db);
    }
}
fn bind_unknown_encoding(e: &mut dyn Api, enc: u8) {
    let db = e.open(":memory:");
    let st = prepared(e, db, "SELECT typeof(?1), hex(?1), ?1='abc'");
    for v in [None, Some(&b"abc"[..]), Some(b"\xff\xfeA\0")] {
        let rc = e.bind(st, 1, Bind::Text64(v, enc));
        say("bind", rc);
        say("row", rest(e, st));
        e.reset(st);
    }
    say("state", state(e, db));
    e.finalize(st);
    e.close(db);
}
fn bind_misuse(e: &mut dyn Api) {
    let db = e.open(":memory:");
    let st = prepared(e, db, "SELECT ?1, :b, @c, $d::x(y), ?9");
    say("parameters", e.statement(st, "parameters"));
    for i in [-1, 0, 1, 2, 3, 4, 5, 8, 9, 10] {
        say("name", format!("{i}:{}", e.parameter_name(st, i)));
    }
    for n in [
        &b"?1"[..],
        b":b",
        b"@c",
        b"$d::x(y)",
        b"?9",
        b"b",
        b"",
        b":B",
        b":b\0x",
    ] {
        say(&esc(n), e.parameter_index(st, n));
    }
    for i in [-1, 0, 10, i32::MAX, i32::MIN] {
        say("range", format!("{i}:{}", e.bind(st, i, Bind::Int(1))));
        say("state", state(e, db));
    }
    say("good", e.bind(st, 9, Bind::Int(1)));
    say("state", state(e, db));
    say("large", e.bind(st, 1, Bind::Zero64(1 << 40)));
    say("state", state(e, db));
    say("large", e.bind(st, 1, Bind::Zero64(u64::MAX)));
    say("negative", e.bind(st, 1, Bind::Zero(-5)));
    say("least", e.bind(st, 2, Bind::Zero(i32::MIN)));
    say("nan", e.bind(st, 3, Bind::Real(f64::NAN)));
    say("inf", e.bind(st, 4, Bind::Real(f64::NEG_INFINITY)));
    say("expanded", e.statement(st, "expanded"));
    say("step", e.step(st));
    for (i, w) in [
        (0, "bytes"),
        (1, "type"),
        (2, "type"),
        (3, "double"),
        (4, "int"),
    ] {
        say(w, e.column(st, i, w));
    }
    for b in [
        Bind::Int(2),
        Bind::Text(Some(b"x")),
        Bind::Null,
        Bind::Zero(1),
    ] {
        say("running", e.bind(st, 1, b));
        say("state", state(e, db));
    }
    say("clear", e.clear(st));
    say("end", rest(e, st));
    say("done, not reset", e.bind(st, 1, Bind::Int(3)));
    e.reset(st);
    say("reset", e.bind(st, 1, Bind::Int(3)));
    // to another statement
    let (a, b) = (
        prepared(e, db, "SELECT ?, ?"),
        prepared(e, db, "SELECT ?2, ?1"),
    );
    e.bind(a, 1, Bind::Text(Some(b"one")));
    e.bind(a, 2, Bind::Int(2));
    say("transfer", e.transfer(a, b));
    say("from", rest(e, a));
    say("to", rest(e, b));
    say("other count", e.transfer(a, st));
    for s in [a, b, st] {
        e.finalize(s);
    }
    say("close", e.close(db));
}

const READ: [&str; 9] = [
    "type", "int", "int64", "double", "text", "bytes", "text16", "bytes16", "blob",
];
fn columns(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(
        e,
        db,
        "CREATE TABLE t(a VARCHAR(10), b); INSERT INTO t VALUES(1,2)",
    );
    // before the first row, out of range, after the last
    let st = prepared(e, db, "SELECT a, b+1 AS c, x.rowid FROM t AS x");
    for i in [-1, 0, 1, 2, 3, 99] {
        let v: Vec<String> = ["name", "decltype", "database", "table", "origin"]
            .iter()
            .map(|w| e.column(st, i, w))
            .collect();
        say("column", format!("{i}:{}", v.join(",")));
    }
    for when in ["before", "on", "after", "reset"] {
        if when == "on" || when == "after" {
            say("step", e.step(st));
        }
        if when == "reset" {
            e.reset(st);
        }
        say(when, e.statement(st, "data"));
        for i in [-1, 0, 3] {
            let v: Vec<String> = READ.iter().map(|w| e.column(st, i, w)).collect();
            say("read", format!("{i}:{}", v.join(",")));
            say("state", state(e, db));
        }
    }
    e.finalize(st);
    say("close", e.close(db));
}
const ODD: &str = "SELECT x'616263', x'', '', '12abc', ' 12 ', '0x1F', '1e400', -1e400, 9.3e18, -0.0, x'00', x'3132', '9223372036854775808', x'd834dd1e00', 0.1, 1e15, 123456789012345678";
fn conversions(e: &mut dyn Api, of: &str) {
    let db = e.open(":memory:");
    must(e, db, &format!("PRAGMA encoding='{of}'"));
    let st = prepared(e, db, ODD);
    // in this order, in the other order, and each alone
    for way in 0..2 {
        assert_eq!(e.step(st), 100);
        for i in 0..17 {
            let mut order = READ.to_vec();
            if way == 1 {
                order.reverse();
            }
            let v: Vec<String> = order.iter().map(|w| e.column(st, i, w)).collect();
            say(
                of,
                format!("{i}:{},{}", v.join(","), e.column(st, i, "type")),
            );
        }
        e.reset(st);
    }
    for w in ["text16", "blob", "text", "bytes16"] {
        assert_eq!(e.step(st), 100);
        let v: Vec<String> = (0..17).map(|i| e.column(st, i, w)).collect();
        say(w, v.join(","));
        e.reset(st);
    }
    e.finalize(st);
    e.close(db);
}
fn function_values(e: &mut dyn Api) {
    for of in ["UTF-8", "UTF-16le", "UTF-16be"] {
        let db = e.open(":memory:");
        must(e, db, &format!("PRAGMA encoding='{of}'"));
        for enc in [1, 2, 3, 4] {
            let f: Fx = Box::new(|e, c, v| {
                for v in v {
                    let first: Vec<String> = [
                        "type", "encoding", "subtype", "frombind", "nochange", "numeric", "type",
                        "int64", "text", "encoding", "text16", "encoding", "bytes", "blob",
                    ]
                    .iter()
                    .map(|w| e.value(*v, w))
                    .collect();
                    let d = e.value_dup(*v).unwrap();
                    let copy: Vec<String> = ["type", "encoding", "subtype", "frombind", "bytes"]
                        .iter()
                        .map(|w| e.value(d, w))
                        .collect();
                    e.value_free(d);
                    say(
                        "value",
                        format!("{} dup {}", first.join(","), copy.join(",")),
                    );
                }
                e.result(c, Res::Value(v[0]));
            });
            say(of, e.function(db, b"see", -1, enc, Some(f), None, None));
            let st = prepared(
                e,
                db,
                "SELECT see(?1, 'a', '12', '1.5x', x'616263', NULL, 7, json('[1]')), see('')",
            );
            e.bind(st, 1, Bind::Text(Some(b"\xc3\xa9")));
            say("row", rest(e, st));
            e.finalize(st);
        }
        e.close(db);
    }
}
fn function_results(e: &mut dyn Api) {
    let db = e.open(":memory:");
    // the last one counts, an error stays an error
    let f: Fx = Box::new(|e, c, v| {
        let n: i32 = e.value(v[0], "int").parse().unwrap();
        let mut rc = 0;
        let list: Vec<Res> = match n {
            0 => vec![],
            1 => vec![Res::Text(Some(b"a\0b"))],
            2 => vec![Res::Text(None)],
            3 => vec![Res::Text(Some(b""))],
            4 => vec![Res::Error(None)],
            5 => vec![Res::Error(Some(b""))],
            6 => vec![Res::Error(Some(b"a\0b"))],
            7 => vec![Res::Error(Some(b"text")), Res::Code(19)],
            8 => vec![Res::Code(2067), Res::Error(Some(b"text"))],
            9 => vec![Res::Code(0)],
            10 => vec![Res::Code(100)],
            11 => vec![Res::Code(101)],
            12 => vec![Res::Code(-1)],
            13 => vec![Res::Code(9999)],
            14 => vec![Res::Code(1), Res::Int(5)],
            15 => vec![Res::Error(Some(b"text")), Res::Int(5)],
            16 => vec![Res::TooBig],
            17 => vec![Res::NoMem],
            18 => vec![Res::Zero(-3)],
            19 => vec![Res::Zero64(1 << 40)],
            20 => vec![Res::Zero64(5)],
            21 => vec![Res::Blob64(None)],
            22 => vec![Res::Blob64(Some(b""))],
            23 => vec![Res::Text64(Some(b"a\0b\0c"), 2)],
            24 => vec![Res::Text64(Some(b"\0a\0b"), 3)],
            25 => vec![Res::Text64(Some(b"\xff\xfea\0"), 4)],
            26 => vec![Res::Text64(Some(b"abc"), 0)],
            27 => vec![Res::Real(f64::NAN)],
            28 => vec![Res::Real(-0.0)],
            29 => vec![Res::Text(Some(b"[1]")), Res::Subtype(74)],
            30 => vec![Res::Subtype(74), Res::Text(Some(b"[1]"))],
            31 => vec![Res::Value(v[0]), Res::Null],
            32 => vec![Res::Value(v[1])],
            33 => vec![Res::Text(Some(b"\xed\xa0\x80\xff"))],
            34 => vec![Res::Error(Some(b"\xff\xc3\xa9"))],
            35 => vec![Res::Code(516)],
            _ => vec![Res::Code(9)],
        };
        for r in list {
            rc = rc * 100 + e.result(c, r);
        }
        if rc != 0 {
            say("rc", rc);
        }
    });
    // (SQLITE_RESULT_SUBTYPE)
    e.function(db, b"r", 2, 1 | 0x100_0000, Some(f), None, None);
    for n in 0..=36 {
        let r = q(
            e,
            db,
            &format!("SELECT typeof(x), hex(x), json_array(x) FROM (SELECT r({n}, 'arg') AS x LIMIT 1 OFFSET 0)"),
        );
        say(&n.to_string(), r);
        say("state", state(e, db));
        say(
            "nested",
            q(e, db, &format!("SELECT json_array(r({n}, 1.5))")),
        );
    }
    say("close", e.close(db));
}
fn function_arguments(e: &mut dyn Api) {
    let db = e.open(":memory:");
    let long = "n".repeat(255);
    let longer = "n".repeat(256);
    let wide = "\u{e9}".repeat(128);
    let f = |v: i32| -> Option<Fx> {
        let h = Held::new(v);
        Some(Box::new(move |e, c, _| {
            e.result(c, Res::Int(h.v() as i64));
        }))
    };
    let end = || -> Option<Fin> { Some(Box::new(|_, _| ())) };
    for n in [-2, -1, 127, 128, 1000, 1001, i32::MAX] {
        say(
            "count",
            format!("{n}:{}", e.function(db, b"c", n, 1, f(n), None, None)),
        );
        say("live", format!("{} {}", live(), e.info(db, "errmsg")));
    }
    for name in [long.as_str(), &longer, &wide, "", "a b", "a\0b", "\u{e9}"] {
        let rc = e.function(db, name.as_bytes(), 0, 1, f(1), None, None);
        say("name", format!("{},{rc}", name.len()));
    }
    say("live", live());
    say("empty", q(e, db, "SELECT \"\"()"));
    say("blank", q(e, db, "SELECT \"a b\"(), a()"));
    say("letter", q(e, db, "SELECT \u{e9}(), \u{c9}()"));
    for enc in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0x800, 0x801, 0x20_0001, -1] {
        let rc = e.function(db, b"e", 0, enc, f(enc), None, None);
        say("encoding", format!("{enc}:{rc} {}", q(e, db, "SELECT e()")));
    }
    let none = || -> Option<Fx> { None };
    say("both", e.function(db, b"m", 0, 1, f(1), f(1), end()));
    say("state", state(e, db));
    say("step alone", e.function(db, b"m", 0, 1, none(), f(1), None));
    say("end alone", e.function(db, b"m", 0, 1, none(), None, end()));
    say("not there", e.function(db, b"m", 0, 1, None, None, None));
    say("live", live());
    // a built-in one, removed and overloaded
    say("abs", e.function(db, b"abs", 1, 1, None, None, None));
    say("abs(-1)", q(e, db, "SELECT abs(-1)"));
    say("own", e.function(db, b"abs", 1, 1, f(6), None, None));
    say("abs(-1)", q(e, db, "SELECT abs(-1)"));
    for (name, n) in [
        (&b"abs"[..], 1),
        (b"late", 2),
        (b"late", -1),
        (b"", 0),
        (b"x", 2000),
    ] {
        say(
            "overload",
            format!("{},{n}:{}", esc(name), e.overload(db, name, n)),
        );
    }
    say("late", q(e, db, "SELECT late(1,2)"));
    say("deterministic", {
        e.function(db, b"det", 0, 1, f(1), None, None);
        must(e, db, "CREATE TABLE t(a)");
        q(e, db, "CREATE INDEX i ON t(det())")
    });
    say("close", format!("{},live {}", e.close(db), live()));
}

fn errors(e: &mut dyn Api) {
    let db = e.open(":memory:");
    say("new", state(e, db));
    must(
        e,
        db,
        "CREATE TABLE t(a INTEGER PRIMARY KEY, b UNIQUE NOT NULL)",
    );
    for sql in [
        "SELECT * FROM nosuch",
        "SELECT a, nosuch FROM t",
        "SELECT '\u{e9}\u{1d11e}', nosuch",
        "INSERT INTO t VALUES(1,NULL)",
        "SELECT 1 +",
        "SELECT \"unterminated",
        "SELECT 1; SELECT 2",
        "  SELECT max(a, FROM t",
        "",
    ] {
        say(sql, run(e, db, sql));
        say("state", state(e, db));
        say("wide", e.info(db, "errmsg16"));
    }
    for (rc, m) in [
        (0, &b"none"[..]),
        (1, b"own text"),
        (2067, b""),
        (19, b"\xff\xc3\xa9"),
        (-1, b"minus"),
        (9999, b"much"),
        (100, b"row"),
        (7, b"memory"),
        (21, b"misuse\0cut"),
    ] {
        say("set", format!("{rc}:{}", e.set_errmsg(db, rc, m)));
        say("state", state(e, db));
        say("wide", e.info(db, "errmsg16"));
    }
    say("next", q(e, db, "SELECT 1"));
    say("state", state(e, db));
    for rc in (-2..=30).chain([99, 100, 101, 102, 256, 266, 516, 2067, 9999, i32::MIN]) {
        say(&rc.to_string(), e.errstr(rc));
    }
    say("close", e.close(db));
}

fn prepares(e: &mut dyn Api) {
    let db = e.open(":memory:");
    for sql in [
        None,
        Some(&b""[..]),
        Some(b" -- only a comment"),
        Some(b"/* open"),
        Some(b";;"),
        Some(b"SELECT 1"),
        Some(b"SELECT 1;"),
        Some(b"SELECT 1; SELECT 2 "),
        Some(b"SELECT 1\0; SELECT 2"),
        Some(b"SELECT 1;\0"),
        Some(b"SELECT 1;\0\0\0"),
        Some(b"\0SELECT 1"),
        Some(b"SELECT '\xff\xfe'; x"),
        Some(b"\xef\xbb\xbfSELECT 1; x"),
        Some(b"SELECT '\xc3\xa9\xf0\x9d\x84\x9e'; tail"),
        Some(b"SELECT nosuch"),
    ] {
        for wide in [false, true] {
            let text = sql.map(|s| match wide {
                false => s.to_vec(),
                // (each byte a unit: the letters beyond ASCII become others)
                true => s.iter().flat_map(|&c| [c, 0]).collect(),
            });
            let (rc, st, left) = e.prepare(db, text.as_deref(), wide);
            let r = match st {
                None => "no statement".to_string(),
                Some(st) => {
                    let r = format!("{} {}", e.statement(st, "sql"), rest(e, st));
                    e.finalize(st);
                    r
                }
            };
            say(
                &sql.map_or("none".into(), esc),
                format!("{wide} {rc},{left} {r} {}", state(e, db)),
            );
        }
    }
    // half a unit at the end, a pair cut in two, the other byte order
    for sql in [
        &b"S\0E\0L\0E\0C\0T\0 \x001\0;\0x\0y"[..],
        b"S\0E\0L\0E\0C\0T\0 \x001\x000",
        b"S\0E\0L\0E\0C\0T\0'\x00\x34\xd8'\0",
        b"\xff\xfeS\0E\0L\0E\0C\0T\0 \x001\0",
        b"\0S\0E\0L\0E\0C\0T\0 \x001",
        b"S",
    ] {
        let (rc, st, left) = e.prepare(db, Some(sql), true);
        let r = match st {
            None => "no statement".to_string(),
            Some(st) => {
                let r = rest(e, st);
                e.finalize(st);
                r
            }
        };
        say(&esc(sql), format!("{rc},{left} {r} {}", state(e, db)));
    }
    say("close", e.close(db));
}

fn statements(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(
        e,
        db,
        "CREATE TABLE t(a, b); INSERT INTO t VALUES(1,2),(3,4)",
    );
    let all = [
        "SELECT a FROM t WHERE b=:x",
        "INSERT INTO t VALUES(5, $y)",
        "EXPLAIN SELECT 1",
        "EXPLAIN QUERY PLAN SELECT * FROM t",
        "BEGIN",
        "PRAGMA user_version=3",
        "CREATE TABLE IF NOT EXISTS t(z)",
        "SELECT 'It''s', x'00', 1.50, \"a\" FROM t WHERE a IN (1,2,3)",
    ];
    let list: Vec<H> = all.iter().map(|sql| prepared(e, db, sql)).collect();
    for st in &list {
        let v: Vec<String> = [
            "sql",
            "expanded",
            "normalized",
            "readonly",
            "busy",
            "isexplain",
            "columns",
        ]
        .iter()
        .map(|w| e.statement(*st, w))
        .collect();
        say("statement", v.join("|"));
    }
    let mut walk = Vec::new();
    let mut st = e.next_stmt(db, None);
    while let Some(s) = st {
        walk.push(e.statement(s, "sql"));
        st = e.next_stmt(db, Some(s));
    }
    say("all", walk.join("|"));
    let st = list[0];
    for mode in [1, 2, 0, 3, -1] {
        say("explain", format!("{mode}:{}", e.explain(st, mode)));
        say(
            "is",
            format!(
                "{},{}",
                e.statement(st, "isexplain"),
                e.statement(st, "columns")
            ),
        );
        say("state", state(e, db));
    }
    e.explain(st, 2);
    say("plan", rest(e, st));
    e.reset(st);
    e.explain(st, 0);
    e.bind(st, 1, Bind::Int(2));
    say("row", e.step(st));
    say(
        "running",
        format!("{},{}", e.explain(st, 1), e.statement(st, "busy")),
    );
    e.reset(st);
    say("explain an EXPLAIN", e.explain(list[2], 0));
    say("rows", rest(e, list[2]));
    // the text with values, over the limit
    say("limit", e.limit(db, 0, 60));
    e.bind(st, 1, Bind::Text(Some(&[b'x'; 40])));
    say("too long", e.statement(st, "expanded"));
    for st in list {
        e.finalize(st);
    }
    say("close", e.close(db));
}

fn connection(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(e, db, "ATTACH ':memory:' AS two; CREATE TABLE two.t(a)");
    for n in -1..4 {
        say("name", format!("{n}:{}", e.db_name(db, n)));
    }
    for n in [
        None,
        Some("main"),
        Some("two"),
        Some("TWO"),
        Some("temp"),
        Some("no"),
        Some(""),
    ] {
        say("transaction", format!("{n:?}:{}", e.schema(db, "txn", n)));
        if n.is_some() {
            say(
                "read only",
                format!("{n:?}:{}", e.schema(db, "readonly", n)),
            );
        }
    }
    must(e, db, "BEGIN; INSERT INTO two.t VALUES(1)");
    for n in [None, Some("main"), Some("two"), Some("temp")] {
        say("writing", format!("{n:?}:{}", e.schema(db, "txn", n)));
    }
    say("end", run(e, db, "COMMIT"));
    say("detach", run(e, db, "DETACH two"));
    say("name", e.db_name(db, 2));
    for id in -1..16 {
        let first = e.limit(db, id, -1);
        let v: Vec<i32> = [0, i32::MAX, i32::MIN, 5, -1]
            .iter()
            .map(|v| e.limit(db, id, *v))
            .collect();
        say("limit", format!("{id}:{first} {v:?}"));
        e.limit(db, id, first);
    }
    say("close", e.close(db));
}

fn tables(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(e, db, "CREATE TABLE t(a INTEGER PRIMARY KEY AUTOINCREMENT, b VARCHAR(9) COLLATE nocase NOT NULL, c); CREATE TABLE w(k TEXT PRIMARY KEY, v) WITHOUT ROWID; CREATE VIEW v AS SELECT * FROM t; INSERT INTO t VALUES(1,'x',NULL),(2,'',x'410042')");
    for sql in [
        &b"SELECT * FROM t"[..],
        b"SELECT * FROM t WHERE 0",
        b"SELECT 1, 2; SELECT 3, 4",
        b"SELECT 1; SELECT 2, 3",
        b"SELECT nosuch",
        b"",
        b"CREATE TABLE more(x)",
        b"SELECT 1; SELECT nosuch",
        b"SELECT 5\0 garbage",
    ] {
        say(&esc(sql), e.get_table(db, sql));
        say("state", state(e, db));
    }
    for (z, t, c) in [
        (None, "t", Some("a")),
        (Some("main"), "T", Some("B")),
        (None, "t", Some("rowid")),
        (None, "t", None),
        (None, "w", Some("k")),
        (None, "w", Some("rowid")),
        (None, "v", Some("a")),
        (None, "v", None),
        (None, "no", None),
        (None, "t", Some("no")),
        (Some("no"), "t", Some("a")),
        (None, "sqlite_schema", Some("name")),
        (None, "", None),
    ] {
        say(
            "column",
            format!("{z:?}.{t}.{c:?}:{}", e.metadata(db, z, t, c)),
        );
        say("state", state(e, db));
    }
    // blobs that cannot be opened, and values that are no blob
    for (t, c, row, w) in [
        ("t", "b", 1, 0),
        ("t", "c", 1, 0),
        ("t", "a", 1, 0),
        ("t", "no", 1, 0),
        ("no", "a", 1, 0),
        ("v", "a", 1, 0),
        ("w", "v", 1, 0),
        ("t", "b", 99, 0),
        ("t", "b", 1, 1),
        ("t", "c", 2, 0),
    ] {
        let r = match e.blob_open(db, t, c, row, w) {
            Ok(b) => {
                let n = e.blob_bytes(b);
                let r = e.blob_read(b, n as usize, 0);
                let again = e.blob_reopen(b, 2);
                let bytes = e.blob_bytes(b);
                format!("{n} {r:?} {again} {bytes} {}", e.blob_close(b))
            }
            Err(rc) => format!("err {rc}"),
        };
        say("blob", format!("{t}.{c}.{row}.{w}:{r}"));
        say("state", state(e, db));
    }
    say("close", e.close(db));
}

fn texts(e: &mut dyn Api) {
    let some: [&[u8]; 20] = [
        b"",
        b"a",
        b"A",
        b"abc",
        b"a*",
        b"*",
        b"?",
        b"[a-c]b?",
        b"[^a]*",
        b"[]a]",
        b"[a",
        b"a%",
        b"_b_",
        b"%\\%%",
        b"100%",
        b"\xc3\xa9",
        b"\xc3\x89",
        b"\xff",
        b"[\xc3\xa0-\xc3\xaf]",
        b"\xf0\x9d\x84\x9e",
    ];
    for a in some {
        let of = |e: &mut dyn Api, what: &str, n: i64| -> String {
            let v: Vec<String> = some
                .iter()
                .map(|b| e.pure(what, a, b, n).to_string())
                .collect();
            v.join(",")
        };
        say(&esc(a), "");
        say("glob", of(e, "strglob", 0));
        for escape in [0, 92, 97, 0xe9, 0x1d11e, 0xffff_ffff] {
            say("like", format!("{escape}:{}", of(e, "strlike", escape)));
        }
        say("icmp", of(e, "stricmp", 0));
        for n in [-1, 0, 1, 2, 99] {
            say("nicmp", format!("{n}:{}", of(e, "strnicmp", n)));
        }
    }
}
fn completes(e: &mut dyn Api) {
    for sql in [
        "",
        ";",
        " ",
        "SELECT 1",
        "SELECT 1;",
        "SELECT 1; -- x",
        "SELECT 1; /* x",
        "SELECT ';",
        "SELECT \";\";",
        "SELECT [;",
        "SELECT `;`;",
        "CREATE TRIGGER a BEGIN SELECT 1;",
        "CREATE TRIGGER a BEGIN SELECT 1; END;",
        "CREATE TEMP TRIGGER a BEGIN SELECT 1; END",
        "CREATE TEMPORARY TRIGGER a BEGIN; end ;",
        "EXPLAIN CREATE TRIGGER a; END;",
        "EXPLAIN QUERY PLAN CREATE TRIGGER a; END;",
        "/**/;",
        "/*;",
        "--;\n",
        "--\n;",
        "\u{e9};",
        ";;x;",
        "create table trigger(a);",
        "END;",
        "x\0;",
    ] {
        let u: Vec<u8> = sql.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        say(
            &sql.escape_default().to_string(),
            format!(
                "{},{},{}",
                e.pure("complete", sql.as_bytes(), b"", 0),
                e.pure("complete16", &u, b"", 0),
                e.pure("incomplete", sql.as_bytes(), b"", 0)
            ),
        );
    }
    say("half a pair", e.pure("complete16", b"\x34\xd8;\0", b"", 0));
    say("invalid", e.pure("complete", b"\xff;", b"", 0));
    for (w, n) in [
        ("select", 6),
        ("SeLeCt", 6),
        ("selectx", 6),
        ("selectx", 7),
        ("select", 5),
        ("select", 0),
        ("select", 1),
        ("select", -1),
        ("as", 2),
        ("rowid", 5),
        ("within", 6),
        ("current_timestamp", 17),
        ("\u{e9}s", 3),
        ("", 0),
    ] {
        say(
            w,
            format!("{n}:{}", e.pure("keyword", w.as_bytes(), b"", n)),
        );
    }
    for w in [
        "SQLITE_THREADSAFE",
        "THREADSAFE",
        "threadsafe=1",
        "THREADSAFE=",
        "THREADSAFE=2",
        "THREAD",
        "SQLITE_",
        "",
        "ENABLE_FTS5",
        "sqlite_enable_fts5",
        "ENABLE_FTS5=1",
        "ENABLE_FTS",
        "OMIT_LOOKASIDE",
    ] {
        say(w, e.pure("option", w.as_bytes(), b"", 0));
    }
}

fn builders(e: &mut dyn Api) {
    let db = e.open(":memory:");
    e.limit(db, 0, 100);
    for of in [None, Some(db)] {
        let s = e.str_new(of).unwrap();
        for (what, b, n) in [
            ("truncate", &b""[..], 0),
            ("append", b"", 0),
            ("append", b"abc", 0),
            ("append", b"d\0e", 0),
            ("appendall", b"\xff\xc3\xa9", 0),
            ("appendall", b"x\0y", 0),
            ("char", b"-", 5),
            ("char", b"-", 0),
            ("char", b"-", -3),
            ("char", b"\xe9", 2),
            ("char", b"\0", 2),
            ("truncate", b"", -1),
            ("truncate", b"", 1000),
            ("truncate", b"", 4),
            ("append", b"XY", 0),
            ("truncate", b"", 0),
            ("append", b"again", 0),
            ("reset", b"", 0),
            ("append", b"new", 0),
            ("char", b"z", 200),
            ("append", b"after", 0),
            ("truncate", b"", 1),
            ("append", b"b", 0),
            ("reset", b"", 0),
            ("append", b"last", 0),
        ] {
            say(what, format!("{},{n}:{}", esc(b), e.str_do(s, what, b, n)));
        }
        say("finish", e.str_do(s, "finish", b"", 0));
        let s = e.str_new(of).unwrap();
        say("nothing", e.str_do(s, "finish", b"", 0));
        let s = e.str_new(of).unwrap();
        e.str_do(s, "char", b"z", 101);
        say("too long", e.str_do(s, "finish", b"", 0));
        say("state", state(e, db));
    }
    say("close", e.close(db));
}
fn blocks(e: &mut dyn Api) {
    for n in [
        0,
        -1,
        i64::from(i32::MIN),
        1,
        7,
        8,
        9,
        100,
        i64::from(i32::MAX),
    ] {
        let p = e.memory("malloc", None, n);
        let size = p.map(|p| e.msize(p) >= n as u64);
        // (2 GiB are refused; how much more than asked for is given is not told)
        say("malloc", format!("{n}:{size:?}"));
        if let Some(p) = p {
            e.memory("free", Some(p), 0);
        }
    }
    for n in [0, 1, 1 << 40, -1, 0x7fff_ff00, 0x7fff_ff01] {
        // (just above what the library ever gives, and far above)
        let p = e.memory("malloc64", None, n);
        say("malloc64", format!("{n}:{}", p.is_some()));
        if let Some(p) = p {
            e.memory("free", Some(p), 0);
        }
    }
    let p = e.memory("realloc", None, 10).unwrap();
    e.block_set(p, 10, 7);
    let q = e.memory("realloc", Some(p), 100_000).unwrap();
    say(
        "grown",
        format!("{},{}", e.msize(q) >= 100_000, e.block_is(q, 10, 7)),
    );
    let p = e.memory("realloc", Some(q), 5).unwrap();
    say(
        "shrunk",
        format!("{},{}", e.msize(p) >= 5, e.block_is(p, 5, 7)),
    );
    say("huge", e.memory("realloc64", Some(p), 1 << 40).is_some());
    say("still there", e.block_is(p, 5, 7));
    say("to 0", e.memory("realloc", Some(p), 0).is_some());
    say("none to 0", e.memory("realloc", None, 0).is_some());
    let p = e.memory("malloc", None, 10).unwrap();
    // (a size below 0 frees it, as 0 does)
    say("to -1", e.memory("realloc", Some(p), -1).is_some());
}
fn filenames(e: &mut dyn Api) {
    let ask = ["a", "A", "b", "", "none", "n"];
    say(
        "some",
        e.filename(&["a", "1", "b", "off", "n", "0x10"], &ask),
    );
    say(
        "odd",
        e.filename(
            &["a", "", "a", "2", "b", "maybe", "n", "9223372036854775808"],
            &ask,
        ),
    );
    say(
        "words",
        e.filename(&["a", "YES", "b", "on", "n", "-7"], &ask),
    );
    say("none", e.filename(&[], &ask));
}
fn arrays(e: &mut dyn Api) {
    let db = e.open(":memory:");
    let st = prepared(
        e,
        db,
        "SELECT group_concat(quote(value)), count(*) FROM carray(?1)",
    );
    let bytes: Vec<u8> = (0..48u8).map(|i| i.wrapping_mul(37)).collect();
    for (n, t) in [
        (3, 0),
        (3, 1),
        (3, 2),
        (0, 0),
        (1, 2),
        (-1, 0),
        (3, 5),
        (3, -1),
        (6, 1),
    ] {
        say(
            "bind",
            format!("{n},{t}:{}", e.bind(st, 1, Bind::Carray(&bytes, n, t))),
        );
        say("state", state(e, db));
        say("rows", rest(e, st));
        e.reset(st);
    }
    say("range", e.bind(st, 2, Bind::Carray(&bytes, 1, 0)));
    say("null", e.bind(st, 1, Bind::Null));
    say("rows", rest(e, st));
    e.finalize(st);
    say("close", e.close(db));
}

// ---------------------------------------------------------------- memory that is given up

const COUNT: &str = "WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<";

/// Large values come and go, on the connection and inside a callback, while
/// other blocks, statements, handles and callbacks stay in use.
fn grow_and_shrink(e: &mut dyn Api) {
    let db = e.open(":memory:");
    must(e, db, &format!("CREATE TABLE t(a INTEGER PRIMARY KEY, b); {COUNT}3000) INSERT INTO t SELECT i, printf('%.*c', i%200, char(65+i%26)) FROM c; CREATE TABLE big(x)"));
    let sum = "SELECT count(*), sum(length(b)*a), sum(unicode(b)*(a%97)) FROM t";
    let first = q(e, db, sum);
    let held = Held::new(3);
    func(
        e,
        db,
        "large",
        1,
        Box::new(move |e, c, v| {
            let n = e.value(v[0], "text");
            let r = q(
                e,
                db,
                &format!("SELECT length(replace(hex(zeroblob({n})),'0','xy'))"),
            );
            say("inside", r);
            e.result(c, Res::Int(held.v() as i64));
        }),
    );
    let walk = prepared(e, db, "SELECT a, b FROM t ORDER BY a");
    let blob = e.blob_open(db, "t", "b", 1999, 0).unwrap();
    let text = e.str_new(None).unwrap();
    e.str_do(text, "append", b"kept text", 0);
    let mut blocks: Vec<(H, usize, u8)> = Vec::new();
    let mut good = 0;
    for round in 0..24u8 {
        // up
        let n = 10_000_000 + 1_000_000 * u32::from(round);
        let r = q(
            e,
            db,
            &format!("SELECT length(replace(hex(zeroblob({n})),'0','xy'))"),
        );
        good += i32::from(r == format!("[{}]", u64::from(n) * 4));
        must(e, db, "INSERT INTO big VALUES(zeroblob(30000000))");
        let size = 1000 + 30_011 * usize::from(round);
        let p = e.memory("malloc64", None, size as i64).unwrap();
        e.block_set(p, size, round);
        blocks.push((p, size, round));
        // and down
        must(e, db, "DELETE FROM big; PRAGMA shrink_memory");
        if round % 6 == 5 {
            let r = q(e, db, "SELECT large(15000000)");
            good += i32::from(r == "[3]");
        }
        for _ in 0..100 {
            good += i32::from(e.step(walk) == 100);
        }
        if round % 3 == 2 {
            let (p, size, with) = blocks.remove(0);
            good += i32::from(e.block_is(p, size, with));
            e.memory("free", Some(p), 0);
        }
    }
    say("good", good);
    say("table", q(e, db, sum) == first);
    say(
        "row",
        format!(
            "{},{}",
            e.column(walk, 0, "text"),
            e.column(walk, 1, "bytes")
        ),
    );
    let (rc, v) = e.blob_read(blob, 150, 40);
    say("blob", format!("{rc},{}", v.iter().all(|c| *c == v[0])));
    say("text", e.str_do(text, "append", b"!", 0));
    say("text", e.str_do(text, "finish", b"", 0));
    for (p, size, with) in blocks {
        say("block", e.block_is(p, size, with));
        e.memory("free", Some(p), 0);
    }
    e.blob_close(blob);
    e.finalize(walk);
    say("check", q(e, db, "PRAGMA integrity_check"));
    say("close", format!("{},live {}", e.close(db), live()));
}

// ---------------------------------------------------------------- time

/// ANSWER <TAB> nanoseconds: the best of three.
fn timed(e: &mut dyn Api, case: &str) -> String {
    let db = e.open(":memory:");
    // (more rows where the original would need less than 50 ms)
    let rows = match case {
        "time_function" | "time_trace_rows" | "time_progress" => 1_200_000,
        _ => 300_000,
    };
    must(e, db, &format!("CREATE TABLE t(a INTEGER PRIMARY KEY, b); {COUNT}{rows}) INSERT INTO t SELECT i, printf('%06d', i*7919%300000) FROM c; CREATE TABLE u(x)"));
    let calls = Arc::new(AtomicI64::new(0));
    let n = calls.clone();
    let count: Cb = Box::new(move |_, _, _| {
        n.fetch_add(1, Ordering::Relaxed);
        0
    });
    let sql: String = match case {
        "time_function" => {
            func(
                e,
                db,
                "id",
                1,
                Box::new(|e, c, v| {
                    e.result(c, Res::Value(v[0]));
                }),
            );
            "SELECT count(id(a)), count(id(b)) FROM t".into()
        }
        "time_aggregate" => {
            let step: Fx = Box::new(|e, c, _| {
                e.add(c, 1);
            });
            let end: Fin = Box::new(|e, c| {
                let v = e.add(c, 0).unwrap_or(0);
                e.result(c, Res::Int(v));
            });
            e.function(db, b"agg", 1, 1, None, Some(step), Some(end));
            "SELECT sum(n) FROM (SELECT agg(b) AS n FROM t GROUP BY a%20000)".into()
        }
        "time_collation" => {
            let f: Cmp = Box::new(|_, a, b| b.cmp(a) as i32);
            e.collation(db, b"back", 1, Some(f));
            "SELECT max(b) FROM (SELECT b FROM t ORDER BY b COLLATE back LIMIT 100000)".into()
        }
        "time_update_hook" => {
            e.hook(db, Hook::Update, Some(count));
            "UPDATE t SET b=a".into()
        }
        "time_trace_rows" => {
            e.hook(db, Hook::Trace(4), Some(count));
            "SELECT a FROM t".into()
        }
        "time_progress" => {
            e.hook(db, Hook::Progress(1), Some(count));
            "SELECT sum(a) FROM t".into()
        }
        "time_grow_and_shrink" => String::new(),
        _ => {
            return unknown(case);
        }
    };
    let mut best = u128::MAX;
    let mut answer = String::new();
    for _ in 0..3 {
        let from = Instant::now();
        if case == "time_grow_and_shrink" {
            // (with 100 MB that stay, so that giving memory up costs something)
            if answer.is_empty() {
                must(
                    e,
                    db,
                    &format!("{COUNT}100) INSERT INTO u SELECT zeroblob(1000000) FROM c"),
                );
            }
            for i in 0..40 {
                let n = 12_000_000 + 500_000 * (i % 7);
                answer = q(
                    e,
                    db,
                    &format!("SELECT length(replace(hex(zeroblob({n})),'0','xy'))"),
                );
                run(
                    e,
                    db,
                    "CREATE TABLE x(y); INSERT INTO x VALUES(1); DROP TABLE x",
                );
            }
        } else if case == "time_trace_rows" {
            let st = prepared(e, db, &sql);
            while e.step(st) == 100 {}
            e.finalize(st);
        } else {
            answer = q(e, db, &sql);
        }
        best = best.min(from.elapsed().as_nanos());
    }
    let calls = calls.load(Ordering::Relaxed);
    e.close(db);
    format!("{answer} {calls}\t{best}")
}

// ---------------------------------------------------------------- time zones

const MOMENTS: [&str; 12] = [
    "1900-01-01 00:00:00",
    "1970-01-01 00:00:00",
    "2023-12-31 23:59:59",
    "2024-01-15 12:00:00",
    "2024-02-29 12:00:00",
    "2024-03-20 12:00:00",
    "2024-07-03 09:46:40",
    "2024-10-29 12:00:00",
    "2024-12-31 23:59:59",
    "2037-07-01 12:00:00",
    "2037-11-28 12:00:00",
    "2050-06-30 12:00:00",
];
fn moments(e: &mut dyn Api) {
    let db = e.open(":memory:");
    for m in MOMENTS {
        let r = q(
            e,
            db,
            &format!("SELECT strftime('%m-%d %H:%M:%S','{m}','localtime'), strftime('%m-%d %H:%M:%S','{m}','utc')"),
        );
        say(&m[..10], r);
    }
    e.close(db);
}
/// The seconds around the changes of the clock in 2024 (New York, Berlin and
/// Lord Howe), both ways, and there and back.
fn seconds(e: &mut dyn Api) {
    let db = e.open(":memory:");
    for at in [
        1_710_054_000i64,
        1_711_846_800,
        1_712_415_600,
        1_727_535_600,
        1_729_990_800,
        1_730_613_600,
    ] {
        for (what, sql) in [
            ("local", "unixepoch(i,'unixepoch','localtime')"),
            ("utc", "unixepoch(i,'unixepoch','utc')"),
            ("back", "unixepoch(i,'unixepoch','localtime','utc')"),
            (
                "strf",
                "unixepoch(strftime('%s',i,'unixepoch','utc','localtime'),'unixepoch')",
            ),
        ] {
            // (local times are up to 11 hours from UTC: a day about it, and
            // there the seconds around each full and half hour)
            let r = q(
                e,
                db,
                &format!("WITH RECURSIVE c(i) AS (SELECT {at}-43200 UNION ALL SELECT i+1 FROM c WHERE i<{at}+43200) SELECT count(DISTINCT {sql}-i), sum(({sql}-i)*(i%1009)) FROM c WHERE i%1800<40 OR i%1800>1760"),
            );
            say(what, r);
        }
    }
    e.close(db);
}

// ----------------------------------------------------------------

fn unknown(case: &str) -> String {
    eprintln!("unknown case {case}");
    std::process::exit(2)
}
pub fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    let s = match p.downcast_ref::<String>() {
        Some(s) => s.clone(),
        None => p
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .unwrap_or_default(),
    };
    s.replace(['\n', '\t'], " ").chars().take(160).collect()
}

fn case_of(e: &mut dyn Api, case: &str) -> String {
    match case {
        "control_version" => {
            let db = e.open(":memory:");
            say("source", q(e, db, "SELECT sqlite_source_id()"));
        }
        "control_nested_exec" => {
            let db = e.open(":memory:");
            let cb: Cb = Box::new(move |e, _, a| {
                say("row", a.join("|"));
                say("inner", q(e, db, "SELECT 2"));
                0
            });
            let r = e.exec(db, b"SELECT 1 AS x", Some(cb));
            say("exec", format!("{r:?}"));
            say("close", format!("{},live {}", e.close(db), live()));
        }
        "hooks_replaced" => hooks_replaced(e),
        "hook_replaces_itself" => hook_changes_itself(e, true),
        "hook_removes_itself" => hook_changes_itself(e, false),
        "hook_parameters" => hook_parameters(e),
        "hook_reads_counters" => hook_reads_counters(e),
        "hook_answers" => answers(e),
        "authorizer_after_prepare" => authorizer_after_prepare(e),
        "collation_needed" => collation_needed(e),
        "busy_handler" => busy(e),
        "wal_hook" => wal(e),
        "unlock_notify" => unlock_notify(e),
        "trace" => trace(e),
        "nested_function" => nested_function(e),
        "function_changes_itself" => function_changes_itself(e),
        "collation_with_api" => collation_with_api(e),
        "collation_bytes" => collation_bytes(e),
        "exec_callback" => exec_callback(e),
        "aggregates" => aggregates(e),
        "fts5_extension" => fts5_extension(e),
        "interrupts" => interrupts(e),
        "bindings" => bindings(e),
        "bind_encoding_0" => bind_unknown_encoding(e, 0),
        "bind_encoding_5" => bind_unknown_encoding(e, 5),
        "bind_encoding_8" => bind_unknown_encoding(e, 8),
        "bind_misuse" => bind_misuse(e),
        "columns" => columns(e),
        "conversions_utf8" => conversions(e, "UTF-8"),
        "conversions_utf16" => conversions(e, "UTF-16le"),
        "function_values" => function_values(e),
        "function_results" => function_results(e),
        "function_arguments" => function_arguments(e),
        "errors" => errors(e),
        "prepares" => prepares(e),
        "statements" => statements(e),
        "connection" => connection(e),
        "tables" => tables(e),
        "texts" => texts(e),
        "completes" => completes(e),
        "builders" => builders(e),
        "blocks" => blocks(e),
        "filenames" => filenames(e),
        "arrays" => arrays(e),
        "grow_and_shrink" => grow_and_shrink(e),
        "tz_moments" => moments(e),
        "tz_seconds" => seconds(e),
        _ if case.starts_with("time_") => return timed(e, case),
        _ => return unknown(case),
    }
    said()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (ox, case) = (a[1] == "ox", a[2].clone());
    let new: fn() -> Box<dyn Api> = if ox {
        || Box::new(ox_sqlite::Library::new())
    } else {
        || Box::new(orig::Orig)
    };
    if let Some(kind) = case.strip_prefix("panic_") {
        let r = if ox {
            panic_in(new, kind)
        } else {
            panic_expected(kind)
        };
        println!("{r}");
        return;
    }
    match catch_unwind(|| case_of(new().as_mut(), &case)) {
        Ok(r) => println!("{r}"),
        // (what was done before it)
        Err(p) if ox => println!("{} PANIC {}", said(), panic_text(p.as_ref())),
        Err(p) => resume_unwind(p),
    }
}
