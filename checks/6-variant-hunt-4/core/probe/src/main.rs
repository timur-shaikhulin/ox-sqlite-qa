//! The C runtime, mathematics, time zones and callbacks' lifetimes, through
//! SQLite's C API: `core-probe orig|ox CASE`. One engine and one case per
//! process. Every case is written once, over the trait `Engine`; what a
//! callback does is written for each engine in orig.rs and ox.rs.
//! All databases are in memory, so no VFS takes part.
mod orig;
mod ox;

use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// What a registration owns: the number its callback answers with. `live()`
/// counts those that are not dropped yet.
pub struct Held(pub i32);
static LIVE: AtomicI64 = AtomicI64::new(0);
impl Held {
    pub fn new(v: i32) -> Held {
        LIVE.fetch_add(1, Ordering::SeqCst);
        Held(v)
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::SeqCst);
    }
}
fn live() -> i64 {
    LIVE.load(Ordering::SeqCst)
}

static OUT: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub fn say(what: &str, v: impl std::fmt::Display) {
    OUT.lock().unwrap().push(format!("{what}={v}"));
}

pub const ANY: i32 = 5;
pub const UTF8: i32 = 1;

pub trait Engine: Sized {
    type Db: Copy;
    type St: Copy;
    type Fts: Copy;
    type Block: Copy;
    /// ox-sqlite: a new instance. The original has one per process.
    fn new() -> Self;
    fn open(&mut self) -> Self::Db;
    fn close(&mut self, db: Self::Db) -> i32;
    fn exec(&mut self, db: Self::Db, sql: &str) -> i32;
    fn errmsg(&mut self, db: Self::Db) -> String;
    fn prepare(&mut self, db: Self::Db, sql: &str) -> Result<Self::St, i32>;
    /// 100: a row, 101: done, else an error
    fn step(&mut self, st: Self::St) -> i32;
    fn columns(&mut self, st: Self::St) -> i32;
    fn column(&mut self, st: Self::St, i: i32) -> String;
    /// The bits of a REAL in column 0, or None for anything else.
    fn real(&mut self, st: Self::St) -> Option<u64>;
    fn bind_real(&mut self, st: Self::St, i: i32, v: f64);
    fn bind_held(&mut self, st: Self::St, i: i32, v: i32) -> i32;
    fn clear(&mut self, st: Self::St) -> i32;
    fn reset(&mut self, st: Self::St) -> i32;
    fn finalize(&mut self, st: Self::St) -> i32;
    fn malloc(&mut self, n: u64) -> Option<Self::Block>;
    fn free(&mut self, p: Self::Block);
    fn fill(&mut self, p: Self::Block, n: usize, with: u8);
    fn used(&mut self) -> i64;
    fn limit(&mut self, n: i64);

    /// Functions without parameters that answer `v`.
    fn function(&mut self, db: Self::Db, name: &str, enc: i32, v: i32) -> i32;
    fn function16(&mut self, db: Self::Db, name: &str, enc: i32, v: i32) -> i32;
    fn function_v2(&mut self, db: Self::Db, name: &str, enc: i32, v: i32) -> i32;
    fn delete_function(&mut self, db: Self::Db, name: &str, enc: i32) -> i32;
    /// The sum of a window plus `v`; `whole`: with xValue and xInverse.
    fn window(&mut self, db: Self::Db, name: &str, enc: i32, v: i32, whole: bool) -> i32;
    /// Functions for rtree's MATCH that take every box.
    fn geometry(&mut self, db: Self::Db, name: &str) -> i32;
    fn query(&mut self, db: Self::Db, name: &str, v: i32) -> i32;
    /// A module of one row, `v`. It is a table by itself; `create`: it also
    /// serves CREATE VIRTUAL TABLE.
    fn module(&mut self, db: Self::Db, name: &str, v: i32, create: bool) -> i32;
    fn drop_modules(&mut self, db: Self::Db, keep: Option<&[&str]>) -> i32;
    fn set_data(&mut self, db: Self::Db, name: &str, v: Option<i32>) -> i32;
    fn data(&mut self, db: Self::Db, name: &str) -> String;
    /// aux(i, x, v), aux_two(i, x), box(v), unbox(p), unbox_other(p)
    fn install(&mut self, db: Self::Db);
    /// The pages to free: at most `v` of them.
    fn autovacuum(&mut self, db: Self::Db, v: Option<i32>) -> i32;
    /// A hook that, on its first row, puts another in its place, which
    /// removes itself on its second.
    fn preupdate(&mut self, db: Self::Db);
    /// 'a': cancels itself and registers 'b'. 'b': makes the function b().
    /// 'n': cancels itself and opens a connection. 'r': resets all.
    fn auto(&mut self, which: char) -> i32;
    fn auto_reset(&mut self);
    fn fts5(&mut self, db: Self::Db) -> Self::Fts;
    /// 0: a tokenizer, 1: a tokenizer of version 2, 2: a function
    fn fts5_add(&mut self, api: Self::Fts, kind: u8, name: &str) -> i32;

    /// The rows left, and the error if there is one.
    fn rest(&mut self, st: Self::St) -> String {
        let mut out = String::new();
        loop {
            match self.step(st) {
                100 => {
                    let n = self.columns(st);
                    let row: Vec<String> = (0..n).map(|i| self.column(st, i)).collect();
                    out.push_str(&format!("[{}]", row.join("|")));
                }
                101 => return out,
                rc => {
                    out.push_str(&format!("err {rc}"));
                    return out;
                }
            }
        }
    }
    /// The rows of a statement, or its error with the message.
    fn q(&mut self, db: Self::Db, sql: &str) -> String {
        match self.prepare(db, sql) {
            Err(rc) => format!("err {rc} {}", self.errmsg(db)),
            Ok(st) => {
                let mut out = self.rest(st);
                if out.contains("err ") {
                    out.push(' ');
                    out.push_str(&self.errmsg(db));
                }
                self.finalize(st);
                out
            }
        }
    }
}

pub fn panic_text(e: &(dyn std::any::Any + Send)) -> String {
    let s = match e.downcast_ref::<String>() {
        Some(s) => s.clone(),
        None => e
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .unwrap_or_default(),
    };
    s.replace(['\n', '\t'], " ").chars().take(160).collect()
}

fn fnv(h: u64, v: u64) -> u64 {
    v.to_le_bytes()
        .iter()
        .fold(h, |h, &c| (h ^ c as u64).wrapping_mul(0x100_0000_01b3))
}
const FNV: u64 = 0xcbf2_9ce4_8422_2325;

/// The same numbers on every run.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 ^ (self.0 >> 31)
    }
}

// ---------------------------------------------------------------- registration without memory

/// A registration under every heap limit from "nothing more" to "enough", in
/// steps of 8 bytes, each in a new connection. What is printed is the set of
/// outcomes seen, CODE:ANSWER afterwards, not where each begins: ox-sqlite
/// needs a little more memory for its copies of the arguments.
fn sweep<E: Engine>(
    setup: &str,
    before: fn(&mut E, E::Db, &str) -> i32,
    register: fn(&mut E, E::Db, &str) -> i32,
    ask: &str,
) -> String {
    let name = format!("n{}", "a".repeat(199));
    let ask = ask.replace("NAME", &name);
    let mut seen = BTreeSet::new();
    for k in 0..=250i64 {
        let one = catch_unwind(AssertUnwindSafe(|| {
            let mut e = E::new();
            let db = e.open();
            assert_eq!(e.exec(db, setup), 0, "setup");
            assert_eq!(before(&mut e, db, &name), 0, "before");
            let used = e.used();
            e.limit(used + 8 * k);
            let rc = register(&mut e, db, &name);
            e.limit(0);
            let first = e.q(db, &ask);
            let again = e.q(db, "SELECT 5");
            let closed = e.close(db);
            let more = if again == "[5]" && closed == 0 {
                String::new()
            } else {
                format!(" then {again}, close {closed}")
            };
            format!("{rc}:{}{more}", first.replace(&name, "NAME"))
        }));
        seen.insert(match one {
            Ok(s) => s,
            Err(p) => format!("PANIC {}", panic_text(p.as_ref())),
        });
    }
    let seen: Vec<String> = seen.into_iter().collect();
    format!("{{{}}} live={}", seen.join(", "), live())
}

fn nothing<E: Engine>(_: &mut E, _: E::Db, _: &str) -> i32 {
    0
}

fn sweep_fts5<E: Engine>(kind: u8) -> String {
    let name = format!("n{}", "a".repeat(199));
    let ask = if kind == 2 {
        format!("SELECT {name}(f) FROM f WHERE f MATCH 'x'")
    } else {
        format!("CREATE VIRTUAL TABLE g USING fts5(a, tokenize='{name}')")
    };
    let mut seen = BTreeSet::new();
    for k in 0..=250i64 {
        let one = catch_unwind(AssertUnwindSafe(|| {
            let mut e = E::new();
            let db = e.open();
            let sql = "CREATE VIRTUAL TABLE f USING fts5(a); INSERT INTO f VALUES('x')";
            assert_eq!(e.exec(db, sql), 0);
            let api = e.fts5(db);
            let used = e.used();
            e.limit(used + 8 * k);
            let rc = e.fts5_add(api, kind, &name);
            e.limit(0);
            let first = e.q(db, &ask).replace(&name, "NAME");
            assert_eq!(e.q(db, "SELECT a FROM f"), "[x]", "afterwards");
            assert_eq!(e.close(db), 0, "close");
            format!("{rc}:{first}")
        }));
        seen.insert(match one {
            Ok(s) => s,
            Err(p) => format!("PANIC {}", panic_text(p.as_ref())),
        });
    }
    let seen: Vec<String> = seen.into_iter().collect();
    format!("{{{}}} live={}", seen.join(", "), live())
}

fn out_of_memory<E: Engine>(case: &str) -> String {
    let f = "SELECT NAME()";
    let boxes = "CREATE VIRTUAL TABLE r USING rtree(id,x0,x1); INSERT INTO r VALUES(1,0,1),(2,5,6)";
    let ids = "SELECT group_concat(id) FROM (SELECT id FROM r WHERE id MATCH NAME() ORDER BY id)";
    let sum = "SELECT NAME(column1) FROM (VALUES(1),(2),(3))";
    match case {
        "nomem_function_any" => {
            sweep::<E>("", nothing::<E>, |e, d, n| e.function(d, n, ANY, 42), f)
        }
        "nomem_function16_any" => {
            sweep::<E>("", nothing::<E>, |e, d, n| e.function16(d, n, ANY, 42), f)
        }
        "nomem_function_v2_any" => {
            sweep::<E>("", nothing::<E>, |e, d, n| e.function_v2(d, n, ANY, 42), f)
        }
        "nomem_function_utf8" => {
            sweep::<E>("", nothing::<E>, |e, d, n| e.function(d, n, UTF8, 42), f)
        }
        "nomem_function_any_over_utf8" => sweep::<E>(
            "",
            |e, d, n| e.function(d, n, UTF8, 41),
            |e, d, n| e.function(d, n, ANY, 42),
            f,
        ),
        "nomem_window_function_any" => sweep::<E>(
            "",
            nothing::<E>,
            |e, d, n| e.window(d, n, ANY, 100, true),
            sum,
        ),
        "nomem_rtree_geometry" => sweep::<E>(boxes, nothing::<E>, |e, d, n| e.geometry(d, n), ids),
        "nomem_rtree_query" => sweep::<E>(boxes, nothing::<E>, |e, d, n| e.query(d, n, 1), ids),
        "nomem_module" => sweep::<E>(
            "",
            nothing::<E>,
            |e, d, n| e.module(d, n, 2, false),
            "SELECT v FROM NAME",
        ),
        "nomem_module_replaced" => sweep::<E>(
            "",
            |e, d, n| e.module(d, n, 1, false),
            |e, d, n| e.module(d, n, 2, false),
            "SELECT v FROM NAME",
        ),
        "nomem_fts5_tokenizer" => sweep_fts5::<E>(0),
        "nomem_fts5_tokenizer_v2" => sweep_fts5::<E>(1),
        "nomem_fts5_function" => sweep_fts5::<E>(2),
        "nomem_clientdata" => {
            let mut seen = BTreeSet::new();
            for k in 0..=100i64 {
                for old in [None, Some(1)] {
                    let mut e = E::new();
                    let db = e.open();
                    let name = "d".repeat(200);
                    assert_eq!(e.set_data(db, &name, old), 0);
                    let used = e.used();
                    e.limit(used + 8 * k);
                    let rc = e.set_data(db, &name, Some(2));
                    e.limit(0);
                    let now = e.data(db, &name);
                    seen.insert(format!("old {old:?} code {rc} now {now} live {}", live()));
                    assert_eq!(e.close(db), 0);
                }
            }
            let seen: Vec<String> = seen.into_iter().collect();
            format!("{{{}}} live={}", seen.join(", "), live())
        }
        _ => unknown(case),
    }
}

// ---------------------------------------------------------------- how long a callback lives

fn lifetimes<E: Engine>(case: &str) -> String {
    let mut engine = E::new();
    let e = &mut engine;
    let db = e.open();
    match case {
        "life_function_v2" => {
            say("new", e.function_v2(db, "f", UTF8, 1));
            say("live", live());
            say("other case", e.function_v2(db, "F", UTF8, 2));
            say("live", live());
            say("f", e.q(db, "SELECT f()"));
            say("other encoding", e.function_v2(db, "f", 2, 3));
            say("live", live());
            say("any", e.function_v2(db, "f", ANY, 4));
            say("live", live());
            say("f", e.q(db, "SELECT f()"));
            let st = e
                .prepare(db, "SELECT f() FROM (VALUES(1),(2),(3))")
                .unwrap();
            say("step", e.step(st));
            say("replaced while running", e.function_v2(db, "f", UTF8, 5));
            say("message", e.errmsg(db));
            say("live", live());
            say("any replaced while running", e.function_v2(db, "f", ANY, 6));
            say("live", live());
            say("deleted while running", e.delete_function(db, "f", UTF8));
            say("rest", e.rest(st));
            say("finalize", e.finalize(st));
            say("deleted", e.delete_function(db, "f", UTF8));
            say("live", live());
            say("f", e.q(db, "SELECT f()"));
            say("all deleted", e.delete_function(db, "f", ANY));
            say("live", live());
            say("f", e.q(db, "SELECT f()"));
            say("no such encoding", e.function_v2(db, "f", 77, 7));
            say("live", live());
            say(
                "name too long",
                e.function_v2(db, &"f".repeat(256), UTF8, 8),
            );
            say("live", live());
            say("again", e.function_v2(db, "f", ANY, 9));
        }
        "life_window_function" => {
            let sql = "SELECT group_concat(s) FROM (SELECT w(column1) OVER (ORDER BY column1 ROWS 1 PRECEDING) AS s FROM (VALUES(1),(2),(3),(4)))";
            say("new", e.window(db, "w", UTF8, 0, true));
            say("live", live() > 0);
            say("w", e.q(db, sql));
            say("replaced", e.window(db, "w", ANY, 100, true));
            say("w", e.q(db, sql));
            say("no inverse", e.window(db, "w", UTF8, 1000, false));
            say("w", e.q(db, sql));
            say(
                "aggregate",
                e.q(db, "SELECT w(column1) FROM (VALUES(1),(2))"),
            );
            let st = e.prepare(db, sql).unwrap();
            say("step", e.step(st));
            say("deleted while running", e.delete_function(db, "w", ANY));
            say("finalize", e.finalize(st));
            say("deleted", e.delete_function(db, "w", ANY));
            // (one more for -1 parameters was never there)
            say("live", live());
            say("w", e.q(db, sql));
            say("again", e.window(db, "w", UTF8, 0, true));
        }
        "life_module" => {
            say("new", e.module(db, "m", 1, false));
            say("live", live());
            say("m", e.q(db, "SELECT v FROM m"));
            say("replaced", e.module(db, "m", 2, false));
            say("live", live());
            say("m", e.q(db, "SELECT v FROM m"));
            let st = e
                .prepare(db, "SELECT v, a.column1 FROM m, (VALUES(1),(2),(3)) a")
                .unwrap();
            say("step", e.step(st));
            say("replaced while running", e.module(db, "m", 3, false));
            say("live", live());
            say("rest", e.rest(st));
            say("finalize", e.finalize(st));
            say("m", e.q(db, "SELECT v FROM m"));
            say("live", live());
            // a module with tables of its own
            say("both", e.module(db, "b", 10, true));
            say("table", e.exec(db, "CREATE VIRTUAL TABLE t USING b"));
            say("t", e.q(db, "SELECT v FROM t"));
            say("b", e.q(db, "SELECT v FROM b"));
            say("replaced", e.module(db, "b", 11, true));
            say("live", live());
            say("t", e.q(db, "SELECT v FROM t"));
            say("b", e.q(db, "SELECT v FROM b"));
            say("table", e.exec(db, "CREATE VIRTUAL TABLE u USING b"));
            say("t, u", e.q(db, "SELECT t.v, u.v FROM t, u"));
            say("dropped", e.exec(db, "DROP TABLE t"));
            say("live", live());
            say("kept b", e.drop_modules(db, Some(&["b", "rtree"])));
            say("live", live());
            say("m", e.q(db, "SELECT v FROM m"));
            say("b", e.q(db, "SELECT v FROM b"));
            say("u", e.q(db, "SELECT v FROM u"));
            say("kept none", e.drop_modules(db, None));
            say("live", live());
            say("b", e.q(db, "SELECT v FROM b"));
            say("u", e.q(db, "SELECT v FROM u"));
            say("dropped", e.exec(db, "DROP TABLE u"));
            say("live", live());
        }
        "life_drop_modules_after_other_bytes" => {
            // freed blocks full of 0xa5: the list of names is made of them
            let mut blocks = Vec::new();
            for i in 0..2000usize {
                let n = 8 + i % 120;
                let p = e.malloc(n as u64).unwrap();
                e.fill(p, n, 0xa5);
                blocks.push(p);
            }
            let names: Vec<String> = (1..40).map(|n| "k".repeat(n)).collect();
            for (i, n) in names.iter().enumerate() {
                assert_eq!(e.module(db, n, i as i32, false), 0);
            }
            for p in blocks {
                e.free(p);
            }
            for left in [38usize, 23, 15, 8, 7, 1, 0] {
                let keep: Vec<&str> = names[..left].iter().map(|s| s.as_str()).collect();
                say("drop", e.drop_modules(db, Some(&keep)));
                let there = names
                    .iter()
                    .filter(|n| e.q(db, &format!("SELECT v FROM {n}")).starts_with('['))
                    .count();
                say("left", format!("{there} live {}", live()));
            }
        }
        "life_clientdata" => {
            say("none", e.data(db, "a"));
            say("set", e.set_data(db, "a", Some(1)));
            say("other", e.set_data(db, "A", Some(2)));
            say("live", live());
            say("replaced", e.set_data(db, "a", Some(3)));
            say("live", live());
            say(
                "a",
                format!(
                    "{} {} {}",
                    e.data(db, "a"),
                    e.data(db, "A"),
                    e.data(db, "aa")
                ),
            );
            say("removed", e.set_data(db, "a", None));
            say("live", live());
            say("removed again", e.set_data(db, "a", None));
            say("a", format!("{} {}", e.data(db, "a"), e.data(db, "A")));
            for i in 0..200 {
                assert_eq!(e.set_data(db, &format!("name {}", i % 50), Some(i)), 0);
            }
            say("live", live());
            say("name 7", e.data(db, "name 7"));
            say("empty name", e.set_data(db, "", Some(9)));
            say("empty name", e.data(db, ""));
        }
        "life_auxdata" => {
            e.install(db);
            for sql in [
                // the same text for all rows, and one of its own for each
                "SELECT group_concat(aux(0,'x',column1)) FROM (VALUES(1),(2),(3))",
                "SELECT group_concat(aux(1,'x',column1)) FROM (VALUES(1),(2),(3))",
                "SELECT group_concat(aux(1,column1,column1)) FROM (VALUES(1),(2),(3))",
                "SELECT group_concat(aux(1,'x'||5,column1)) FROM (VALUES(1),(2),(3))",
                "SELECT group_concat(aux(-1,column1,column1)) FROM (VALUES(1),(2),(3))",
                "SELECT group_concat(aux(77,'x',column1)) FROM (VALUES(1),(2),(3))",
                "SELECT aux(1,'x',1), aux(1,'x',2)",
                "SELECT group_concat(aux_two(1,'x')) FROM (VALUES(1),(2),(3))",
            ] {
                say("rows", e.q(db, sql));
                say("live", live());
            }
            let st = e
                .prepare(db, "SELECT aux(1,'x',column1) FROM (VALUES(1),(2),(3))")
                .unwrap();
            say("step", e.step(st));
            say("step", e.step(st));
            say("value", e.column(st, 0));
            say("live", live());
            say("reset", e.reset(st));
            say("live", live());
            say("rows", e.rest(st));
            say("live", live());
            say("reset", e.reset(st));
            say("rows", e.rest(st));
            say("finalize", e.finalize(st));
            say("live", live());
        }
        "life_pointers" => {
            e.install(db);
            for sql in [
                "SELECT unbox(box(5)), unbox_other(box(6)), unbox(7), box(8), typeof(box(9))",
                "SELECT unbox(p), unbox(p) FROM (SELECT box(1) AS p)",
                "WITH a(p) AS MATERIALIZED (SELECT box(1)) SELECT unbox(p) FROM a",
                "SELECT unbox(max(box(3))), unbox(coalesce(NULL, box(4)))",
                "SELECT unbox(iif(1, box(2), 0)), unbox(CAST(box(3) AS TEXT))",
                "SELECT group_concat(unbox(box(column1))) FROM (VALUES(1),(2),(3))",
            ] {
                say("rows", e.q(db, sql));
                say("live", live());
            }
            let st = e.prepare(db, "SELECT unbox(?1), unbox(?1)").unwrap();
            say("bind", e.bind_held(st, 1, 1));
            say("rows", e.rest(st));
            say("live", live());
            say("reset", e.reset(st));
            say("rows", e.rest(st));
            say("bind after the end", e.bind_held(st, 1, 2));
            say("live", live());
            say("reset", e.reset(st));
            say("bind", e.bind_held(st, 1, 3));
            say("live", live());
            say("rows", e.rest(st));
            say("reset", e.reset(st));
            say("clear", e.clear(st));
            say("live", live());
            say("bind", e.bind_held(st, 1, 4));
            say("bind no such", e.bind_held(st, 2, 5));
            say("live", live());
            say("finalize", e.finalize(st));
            say("live", live());
        }
        "life_autovacuum_pages" => {
            say("mode", e.exec(db, "PRAGMA auto_vacuum=FULL; CREATE TABLE t(a INTEGER PRIMARY KEY, b); INSERT INTO t SELECT value, zeroblob(5000) FROM json_each('[1,2,3,4,5,6,7,8,9]')"));
            say("set", e.autovacuum(db, Some(3)));
            say("live", live());
            say("delete", e.exec(db, "DELETE FROM t WHERE a>4"));
            say("free", e.q(db, "PRAGMA freelist_count"));
            say("replaced", e.autovacuum(db, Some(1000)));
            say("live", live());
            say("delete", e.exec(db, "DELETE FROM t WHERE a>2"));
            say("free", e.q(db, "PRAGMA freelist_count"));
            say("none", e.autovacuum(db, Some(0)));
            say("delete", e.exec(db, "DELETE FROM t WHERE a>1"));
            say("free", e.q(db, "PRAGMA freelist_count"));
            say("removed", e.autovacuum(db, None));
            say("live", live());
            say("delete", e.exec(db, "DELETE FROM t"));
            say("free", e.q(db, "PRAGMA freelist_count"));
            say("check", e.q(db, "PRAGMA integrity_check"));
            say("set", e.autovacuum(db, Some(3)));
        }
        "life_rtree_query" => {
            let sql =
                "SELECT group_concat(id) FROM (SELECT id FROM r WHERE id MATCH g(1,2) ORDER BY id)";
            say("table", e.exec(db, "CREATE VIRTUAL TABLE r USING rtree(id,x0,x1); WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<9) INSERT INTO r SELECT i,i,i+1 FROM c"));
            say("new", e.query(db, "g", 1));
            say("live", live());
            say("rows", e.q(db, sql));
            say("replaced", e.query(db, "g", 2));
            say("live", live());
            say("rows", e.q(db, sql));
            say("geometry over it", e.geometry(db, "g"));
            say("rows", e.q(db, sql));
            say("and back", e.query(db, "g", 3));
            say("rows", e.q(db, sql));
        }
        "life_preupdate_hook_replaced_in_itself" => {
            assert_eq!(e.exec(db, "CREATE TABLE t(a INTEGER PRIMARY KEY)"), 0);
            e.preupdate(db);
            say("insert", e.exec(db, "INSERT INTO t VALUES(1),(2),(3),(4)"));
            say("update", e.exec(db, "UPDATE t SET a=a+10"));
            e.preupdate(db);
            say("delete", e.exec(db, "DELETE FROM t"));
        }
        "life_auto_extensions_that_change_the_list" => {
            for start in ["a", "ab", "ba", "n", "bn", "br", "rb", "brab"] {
                say("list", start);
                for c in start.chars() {
                    assert_eq!(e.auto(c), 0);
                }
                for _ in 0..3 {
                    let d = e.open();
                    say("b", e.q(d, "SELECT b()"));
                    assert_eq!(e.close(d), 0);
                }
                e.auto_reset();
                let d = e.open();
                say("after reset", e.q(d, "SELECT b()"));
                assert_eq!(e.close(d), 0);
            }
        }
        _ => {
            unknown(case);
        }
    }
    let closed = e.close(db);
    let mut out = std::mem::take(&mut *OUT.lock().unwrap());
    // (ox-sqlite's function without a destructor of its own is held as well)
    out.push(format!("close={closed}"));
    out.push(format!("live at the end={}", live()));
    out.join("; ")
}

// ---------------------------------------------------------------- mathematics

/// The bits of a REAL function's results over `args`: their hash, and how
/// many are no REAL.
fn bits<E: Engine>(e: &mut E, st: E::St, args: &[Vec<f64>]) -> String {
    let (mut h, mut none) = (FNV, 0);
    for a in args {
        for (i, v) in a.iter().enumerate() {
            e.bind_real(st, i as i32 + 1, *v);
        }
        assert_eq!(e.step(st), 100);
        match e.real(st) {
            Some(b) => h = fnv(h, b),
            None => {
                none += 1;
                h = fnv(h, 1);
            }
        }
        e.reset(st);
    }
    format!("{:08x}/{none}", h as u32)
}

/// Values that are worth one test each, in both signs.
fn edges() -> Vec<f64> {
    let b = f64::from_bits;
    let half: Vec<f64> = vec![
        0.0,
        b(1),
        1e-320,
        f64::MIN_POSITIVE,
        1e-300,
        1e-30,
        b(0x3e30_0000_0000_0000 - 1),
        b(0x3e30_0000_0000_0000),
        b(0x3e40_0000_0000_0000),
        1e-8,
        1e-5,
        0.1,
        0.25,
        0.3,
        0.4142135623730951,
        0.5 - f64::EPSILON / 4.0,
        0.5,
        0.7071067811865476,
        0.75,
        1.0 - f64::EPSILON / 2.0,
        1.0,
        1.0 + f64::EPSILON,
        1.0000001,
        1.4142135623730951,
        1.5,
        2.0 - f64::EPSILON,
        2.0,
        2.0 + 2.0 * f64::EPSILON,
        2.5,
        std::f64::consts::E,
        3.0,
        std::f64::consts::PI,
        10.0,
        22.0,
        100.0,
        709.782712893384,
        709.7827128933841,
        710.4758600739439,
        710.475860073944,
        745.1332191019411,
        745.1332191019412,
        1000.0,
        268435456.0,
        268435455.99999997,
        4503599627370497.5,
        9007199254740993.0,
        1e15,
        1e19,
        1e22,
        1e100,
        1e300,
        f64::MAX,
        f64::INFINITY,
        f64::NAN,
    ];
    let mut all = half.clone();
    all.extend(half.iter().map(|v| -v));
    all
}

const ONE_ARGUMENT: &[&str] = &[
    "acos", "acosh", "asin", "asinh", "atan", "atanh", "ceil", "cos", "cosh", "degrees", "exp",
    "floor", "ln", "log", "log2", "radians", "sin", "sinh", "sqrt", "tan", "tanh", "trunc",
];

/// One function over the edges and over 40,000 values, 4,000 for each range
/// of binary exponents, so that the place of a difference can be seen.
fn one_argument<E: Engine>(f: &str) -> String {
    let mut engine = E::new();
    let e = &mut engine;
    let db = e.open();
    let st = e.prepare(db, &format!("SELECT {f}(?1)")).expect("prepare");
    let edge: Vec<Vec<f64>> = edges().into_iter().map(|v| vec![v]).collect();
    let mut out = vec![format!("edges {}", bits(e, st, &edge))];
    let mut r = Rng(7);
    let mut from = -1022i64;
    for to in [-60i64, -28, -10, -2, 0, 1, 2, 10, 29, 1024] {
        let args: Vec<Vec<f64>> = (0..4000)
            .map(|_| {
                let exp = from + (r.next() % (to - from) as u64) as i64;
                let rest = r.next() & 0x800f_ffff_ffff_ffff;
                vec![f64::from_bits(rest | ((exp + 1023) as u64) << 52)]
            })
            .collect();
        out.push(format!("2^{from}.. {}", bits(e, st, &args)));
        from = to;
    }
    e.finalize(st);
    e.close(db);
    out.join(" ")
}

fn two_arguments<E: Engine>(f: &str) -> String {
    let mut engine = E::new();
    let e = &mut engine;
    let db = e.open();
    let st = e
        .prepare(db, &format!("SELECT {f}(?1,?2)"))
        .expect("prepare");
    let edge = edges();
    let mut out = Vec::new();
    for part in edge.chunks(27) {
        let args: Vec<Vec<f64>> = part
            .iter()
            .flat_map(|a| edge.iter().map(|b| vec![*a, *b]))
            .collect();
        out.push(format!("from {} {}", part[0], bits(e, st, &args)));
    }
    e.finalize(st);
    e.close(db);
    out.join(" ")
}

/// asinh where glibc goes from one formula to the next: by the high 32 bits
/// of the number, so a little above 2 and above 2^28.
fn asinh_near<E: Engine>(case: &str) -> String {
    let mut engine = E::new();
    let e = &mut engine;
    let db = e.open();
    let st = e.prepare(db, "SELECT asinh(?1)").expect("prepare");
    let step = 2f64.powi(-30);
    let mut parts: Vec<(&str, Vec<f64>)> = Vec::new();
    match case {
        "asinh_just_above_2" => {
            parts.push(("below", (1..500).map(|i| 2.0 - i as f64 * step).collect()));
            parts.push(("2", vec![2.0]));
            parts.push(("above", (1..2048).map(|i| 2.0 + i as f64 * step).collect()));
            let next = (2048..2600).map(|i| 2.0 + i as f64 * step).collect();
            parts.push(("next", next));
        }
        _ => {
            let two = 268435456.0;
            parts.push(("below", (1..500).map(|i| two - i as f64).collect()));
            parts.push(("2^28", vec![two]));
            parts.push(("above", (1..256).map(|i| two + i as f64).collect()));
            parts.push(("next", (256..800).map(|i| two + i as f64).collect()));
        }
    }
    let mut out = Vec::new();
    for (name, values) in parts {
        for sign in [1.0, -1.0] {
            let args: Vec<Vec<f64>> = values.iter().map(|v| vec![v * sign]).collect();
            out.push(format!("{name}*{sign} {}", bits(e, st, &args)));
        }
    }
    e.finalize(st);
    e.close(db);
    out.join(" ")
}

// ---------------------------------------------------------------- memory

/// Blocks of 4096 bytes; all but one in `keep` freed; then one large block.
fn holes<E: Engine>(blocks: usize, keep: usize, large: u64) -> String {
    let mut engine = E::new();
    let e = &mut engine;
    let mut all = Vec::new();
    for _ in 0..blocks {
        match e.malloc(4096) {
            Some(p) => all.push(p),
            None => return format!("no memory after {} blocks", all.len()),
        }
    }
    let mut left = Vec::new();
    for (i, p) in all.into_iter().enumerate() {
        if i % keep == 0 {
            left.push(p);
        } else {
            e.free(p);
        }
    }
    let kept = left.len() * 4096 / (1 << 20);
    let got = e.malloc(large).is_some();
    format!(
        "{kept} MiB in use, then a block of {} MiB: {got}",
        large >> 20
    )
}

/// 48 MiB of blocks of one size after the other, all freed in between: over
/// 7 GiB in all.
fn every_size_in_turn<E: Engine>() -> String {
    let mut engine = E::new();
    let e = &mut engine;
    let base = e.used();
    let (mut n, mut sizes, mut odd) = (200u64, 0, 0);
    while n < 40_000_000 {
        let count = ((48 << 20) / n).max(1);
        let mut v = Vec::new();
        for i in 0..count {
            match e.malloc(n) {
                Some(p) => v.push(p),
                None => return format!("no memory for block {i} of {n} bytes, size {sizes}"),
            }
        }
        // (freed from the front, from the back, and every other one first)
        match sizes % 3 {
            0 => {}
            1 => v.reverse(),
            _ => {
                let (a, b): (Vec<_>, Vec<_>) = v.into_iter().enumerate().partition(|x| x.0 % 2 > 0);
                v = a.into_iter().chain(b).map(|x| x.1).collect();
            }
        }
        for p in v {
            e.free(p);
        }
        odd += (e.used() != base) as i32;
        sizes += 1;
        n = n * 109 / 100 + 1;
    }
    format!("{sizes} sizes, {odd} times bytes left")
}

fn sql_holes<E: Engine>(large: u64) -> String {
    let mut engine = E::new();
    let e = &mut engine;
    let db = e.open();
    let mut out = Vec::new();
    for sql in [
        "ATTACH ':memory:' AS m1",
        "ATTACH ':memory:' AS m2",
        "CREATE TABLE m1.k(y)",
        "CREATE TABLE m2.t(x)",
        "CREATE TEMP TRIGGER tr AFTER INSERT ON m2.t BEGIN INSERT INTO k VALUES(zeroblob(4000)); END",
        "WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<62500) INSERT INTO m2.t SELECT zeroblob(40000) FROM c",
        "DROP TRIGGER tr",
        "DETACH m2",
    ] {
        out.push(e.exec(db, sql).to_string());
    }
    out.push(e.q(db, &format!("SELECT length(zeroblob({large})||x'00')")));
    out.push(e.q(db, "SELECT count(*), sum(length(y)) FROM k"));
    out.join(" ")
}

// ---------------------------------------------------------------- time

const MOMENTS: &[&str] = &[
    "1950-07-01 12:00:00",
    "1965-01-01 00:00:00",
    "1970-01-01 00:00:00",
    "1972-07-01 00:00:00",
    "1999-07-03 09:46:40",
    "2000-01-01 00:00:00",
    "2016-12-31 23:59:59",
    "2017-01-01 00:00:00",
    "2020-01-01 12:00:00",
    "2024-01-15 12:00:00",
    "2024-03-28 22:30:00",
    "2024-03-31 01:30:00",
    "2024-07-03 09:46:40",
    "2024-10-26 23:30:00",
    "2024-10-27 01:30:00",
    "2030-07-01 00:00:00",
    "2037-07-01 12:00:00",
    "2037-12-01 12:00:00",
    "2037-12-31 23:59:59",
    "2050-07-01 12:00:00",
];

fn local_time<E: Engine>(case: &str) -> String {
    let mut engine = E::new();
    let e = &mut engine;
    let db = e.open();
    let mut out = Vec::new();
    match case {
        "tz_moments" => {
            for m in MOMENTS {
                out.push(e.q(
                    db,
                    &format!("SELECT strftime('%Y-%m-%d %H:%M:%S','{m}','localtime'), strftime('%m-%d %H:%M:%S','{m}','utc')"),
                ));
            }
        }
        // two years from each date, a time every quarter of an hour, there and back
        "tz_dense" => {
            for (year, from) in [
                (1972, 63072000i64),
                (2007, 1167609600),
                (2011, 1293840000),
                (2023, 1672531200),
                (2036, 2082758400),
            ] {
                let sql = format!(
                    "WITH RECURSIVE c(i,t) AS (SELECT 0,{from} UNION ALL SELECT i+1,t+900 FROM c WHERE t<{}), \
                     d(i,l,u) AS MATERIALIZED (SELECT i, unixepoch(t,'unixepoch','localtime')-t, unixepoch(t,'unixepoch','utc')-t FROM c) \
                     SELECT sum(l*(i%9973+1)), min(l), max(l), sum(u*(i%9973+1)), min(u), max(u) FROM d",
                    from + 63_100_000
                );
                out.push(format!("{year}{}", e.q(db, &sql)));
            }
        }
        // every year SQLite has, at five times, and its first and last ones
        "tz_years" => {
            let sql = "WITH RECURSIVE y(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM y WHERE n<9999), \
                 d(k,s) AS (VALUES(1,'-01-01 00:00:00'),(2,'-03-31 01:30:00'),(3,'-06-15 12:00:00'),(5,'-10-27 02:30:00'),(7,'-12-31 23:59:59')), \
                 a(w,t) AS (SELECT n%97*8+k, printf('%04d',n)||s FROM y, d), \
                 b(w,l,u) AS MATERIALIZED (SELECT w, unixepoch(t,'localtime')-unixepoch(t), unixepoch(t,'utc')-unixepoch(t) FROM a) \
                 SELECT sum(l*w), min(l), max(l), sum(l IS NULL), sum(u*w), min(u), max(u), sum(u IS NULL) FROM b";
            out.push(e.q(db, sql));
            for m in [
                "-4713-11-24 12:00:00",
                "0000-01-01 00:00:00",
                "0001-02-29 00:00:00",
                "1582-10-10 12:00:00",
                "9999-12-31 23:59:59",
            ] {
                out.push(e.q(
                    db,
                    &format!("SELECT datetime('{m}','localtime'), datetime('{m}','utc'), datetime('{m}','localtime','utc'), datetime('{m}','utc','localtime')"),
                ));
            }
        }
        _ => {
            unknown(case);
        }
    }
    e.close(db);
    out.join(" ")
}

/// RESULT <TAB> nanoseconds
fn timed<E: Engine>(case: &str) -> String {
    let mut engine = E::new();
    let e = &mut engine;
    let db = e.open();
    let count = "WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<";
    // (a page cache with gaps: two tables' pages in turn, one of them dropped)
    if case == "time_strings_of_many_sizes_after_gaps" {
        assert_eq!(e.exec(db, "CREATE TABLE a(x); CREATE TABLE b(x); CREATE TRIGGER g AFTER INSERT ON a BEGIN INSERT INTO b VALUES(zeroblob(4000)); END"), 0);
        assert_eq!(
            e.exec(
                db,
                &format!("{count}20000) INSERT INTO a SELECT zeroblob(12000) FROM c")
            ),
            0
        );
        assert_eq!(e.exec(db, "DROP TABLE a"), 0);
    }
    let sql = match case {
        // dates past the last change of a slim file, and all over
        "time_localtime" => format!(
            "{count}3000000) SELECT sum(unixepoch(i*3541,'unixepoch','localtime')) FROM c"
        ),
        "time_utc" => {
            format!("{count}1000000) SELECT sum(unixepoch(i*10007,'unixepoch','utc')) FROM c")
        }
        "time_strings_of_many_sizes" | "time_strings_of_many_sizes_after_gaps" => format!(
            "{count}300000) SELECT sum(length(replace(printf('%.*c',(i*7919)%20011,'x'),'y','z')||i)) FROM c"
        ),
        "time_groups_of_growing_strings" => format!(
            "{count}400000) SELECT sum(n) FROM (SELECT length(group_concat(i||'-'||(i*i))) AS n FROM c GROUP BY i%3000)"
        ),
        _ => return unknown(case),
    };
    let from = Instant::now();
    let r = e.q(db, &sql);
    let ns = from.elapsed().as_nanos();
    format!("{r}\t{ns}")
}

fn unknown(case: &str) -> String {
    eprintln!("unknown case {case}");
    std::process::exit(2)
}

fn run<E: Engine>(case: &str) -> String {
    if let Some(f) = case.strip_prefix("math_1_") {
        assert!(ONE_ARGUMENT.contains(&f));
        return one_argument::<E>(f);
    }
    if let Some(f) = case.strip_prefix("math_2_") {
        return two_arguments::<E>(f);
    }
    if case.starts_with("nomem_") {
        return out_of_memory::<E>(case);
    }
    if case.starts_with("life_") {
        return lifetimes::<E>(case);
    }
    if case.starts_with("tz_") {
        return local_time::<E>(case);
    }
    if case.starts_with("time_") {
        return timed::<E>(case);
    }
    match case {
        "control_version" => {
            let mut e = E::new();
            let db = e.open();
            e.q(db, "SELECT sqlite_source_id()")
        }
        "control_holes_with_room" => holes::<E>(100_000, 14, 900_000_000),
        "holes_then_large_block" => holes::<E>(720_000, 14, 900_000_000),
        "holes_then_block_of_300_mib" => holes::<E>(870_000, 14, 300 << 20),
        "sql_holes_then_large_value" => sql_holes::<E>(900_000_000),
        "every_size_in_turn" => every_size_in_turn::<E>(),
        "asinh_just_above_2" | "asinh_just_above_2pow28" => asinh_near::<E>(case),
        _ => unknown(case),
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (engine, case) = (a[1].as_str(), a[2].as_str());
    let r = match engine {
        "orig" => run::<orig::Orig>(case),
        _ => match catch_unwind(|| run::<ox::Ox>(case)) {
            Ok(s) => s,
            Err(p) => {
                // (what was done before it)
                let before = match OUT.lock() {
                    Ok(o) => o.join("; "),
                    Err(o) => o.into_inner().join("; "),
                };
                format!("{before} PANIC {}", panic_text(p.as_ref()))
            }
        },
    };
    println!("{r}");
}
