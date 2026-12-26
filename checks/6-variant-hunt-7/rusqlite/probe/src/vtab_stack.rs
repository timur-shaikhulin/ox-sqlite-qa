use crate::util::{caught, memory, val};
use rusqlite::vtab::{
    Context, CreateVTab, Filters, IndexInfo, Module, VTab, VTabConnection, VTabCursor, VTabKind,
};
use rusqlite::{Connection, Error, Result};
use std::borrow::Cow;
use std::ffi::CStr;
use std::os::raw::c_int;
use std::path::Path;

pub const CASES: &[&str] = &[
    "vtab_error_texts_all_methods",
    "vtab_error_toobig_nomem_column",
    "vtab_rhs_value_and_collation_bounds",
    "stack_sql_limits_2mb",
    "stack_sql_limits_1mb",
    "stack_ordinary_256kb",
    "stack_cte_savepoint_check_generated",
    "stack_panic_unwind_cleanup",
];

#[derive(Clone)]
struct ErrCfg {
    method: &'static str,
    kind: &'static str,
}

#[cfg(feature = "orig_044")]
#[repr(C)]
struct ErrTab {
    base: rusqlite::vtab::sqlite3_vtab,
    cfg: ErrCfg,
}
#[cfg(not(feature = "orig_044"))]
struct ErrTab {
    cfg: ErrCfg,
}

#[cfg(feature = "orig_044")]
#[repr(C)]
struct ErrCur {
    base: rusqlite::vtab::sqlite3_vtab_cursor,
    cfg: ErrCfg,
    done: bool,
}
#[cfg(not(feature = "orig_044"))]
struct ErrCur {
    cfg: ErrCfg,
    done: bool,
}

fn make_err(kind: &str) -> Error {
    match kind {
        "plain" => Error::ModuleError("plain".into()),
        "empty" => Error::ModuleError(String::new()),
        "nul" => Error::ModuleError("a\0b".into()),
        "long" => Error::ModuleError("x".repeat(600)),
        "toobig" => Error::SqliteFailure(rusqlite::ffi::Error::new(18), Some("custom_toobig".into())),
        "nomem" => Error::SqliteFailure(rusqlite::ffi::Error::new(7), Some("custom_nomem".into())),
        "none_msg" => Error::SqliteFailure(rusqlite::ffi::Error::new(19), None),
        "empty_msg" => Error::SqliteFailure(rusqlite::ffi::Error::new(19), Some(String::new())),
        _ => Error::ModuleError("other".into()),
    }
}

impl ErrCfg {
    fn check(&self, m: &str) -> Result<()> {
        if self.method == m {
            Err(make_err(self.kind))
        } else {
            Ok(())
        }
    }
}

#[cfg(feature = "orig_044")]
unsafe impl Send for ErrTab {}

#[cfg(feature = "orig_044")]
unsafe impl VTab for ErrTab {
    type Aux = ErrCfg;
    type Cursor<'a> = ErrCur;
    fn connect(
        _: &mut VTabConnection,
        aux: Option<&ErrCfg>,
        _: &str,
        _: &str,
        _: &str,
        _: &[&str],
    ) -> Result<(Cow<'static, CStr>, Self)> {
        let cfg = aux.unwrap().clone();
        cfg.check("connect")?;
        Ok((
            c"CREATE TABLE x(a)".into(),
            ErrTab {
                base: rusqlite::vtab::sqlite3_vtab::default(),
                cfg,
            },
        ))
    }
    fn best_index(&self, info: &mut IndexInfo) -> Result<bool> {
        self.cfg.check("best_index")?;
        if self.cfg.method == "rhs_bounds" {
            let r0 = val(info.rhs_value(0).map(|o| o.map(|_| 1)));
            let r99 = val(info.rhs_value(99).map(|o| o.map(|_| 1)));
            let rmax = val(info.rhs_value(usize::MAX).map(|o| o.map(|_| 1)));
            let c0 = val(info.collation(0).map(str::to_owned));
            let c99 = val(info.collation(99).map(str::to_owned));
            return Err(Error::ModuleError(format!(
                "r0={r0}|r99={r99}|rmax={rmax}|c0={c0}|c99={c99}"
            )));
        }
        let _ = info.set_idx_str("p");
        Ok(true)
    }
    fn open(&self) -> Result<ErrCur> {
        self.cfg.check("open")?;
        Ok(ErrCur {
            base: rusqlite::vtab::sqlite3_vtab_cursor::default(),
            cfg: self.cfg.clone(),
            done: false,
        })
    }
}

#[cfg(not(feature = "orig_044"))]
impl VTab for ErrTab {
    type Aux = ErrCfg;
    type Cursor = ErrCur;
    fn connect(
        _: &mut VTabConnection<'_>,
        aux: Option<&ErrCfg>,
        _: &[u8],
        _: &[u8],
        _: &[u8],
        _: &[&[u8]],
    ) -> Result<(Cow<'static, CStr>, Self)> {
        let cfg = aux.unwrap().clone();
        cfg.check("connect")?;
        Ok((c"CREATE TABLE x(a)".into(), ErrTab { cfg }))
    }
    fn best_index(&self, info: &mut IndexInfo) -> Result<bool> {
        self.cfg.check("best_index")?;
        if self.cfg.method == "rhs_bounds" {
            let r0 = val(info.rhs_value(0).map(|o| o.map(|_| 1)));
            let r99 = val(info.rhs_value(99).map(|o| o.map(|_| 1)));
            let rmax = val(info.rhs_value(usize::MAX).map(|o| o.map(|_| 1)));
            let c0 = val(info.collation(0).map(str::to_owned));
            let c99 = val(info.collation(99).map(str::to_owned));
            return Err(Error::ModuleError(format!(
                "r0={r0}|r99={r99}|rmax={rmax}|c0={c0}|c99={c99}"
            )));
        }
        info.set_idx_str("p");
        Ok(true)
    }
    fn open(&mut self) -> Result<ErrCur> {
        self.cfg.check("open")?;
        Ok(ErrCur {
            cfg: self.cfg.clone(),
            done: false,
        })
    }
}

#[cfg(feature = "orig_044")]
impl CreateVTab for ErrTab {
    const KIND: VTabKind = VTabKind::Default;
    fn create(
        db: &mut VTabConnection,
        aux: Option<&ErrCfg>,
        m: &str,
        d: &str,
        t: &str,
        a: &[&str],
    ) -> Result<(Cow<'static, CStr>, Self)> {
        let cfg = aux.unwrap().clone();
        cfg.check("create")?;
        Self::connect(db, Some(&cfg), m, d, t, a)
    }
    fn destroy(&self) -> Result<()> {
        self.cfg.check("destroy")
    }
}

#[cfg(not(feature = "orig_044"))]
impl CreateVTab for ErrTab {
    const KIND: VTabKind = VTabKind::Default;
    fn create(
        db: &mut VTabConnection<'_>,
        aux: Option<&ErrCfg>,
        m: &[u8],
        d: &[u8],
        t: &[u8],
        a: &[&[u8]],
    ) -> Result<(Cow<'static, CStr>, Self)> {
        let cfg = aux.unwrap().clone();
        cfg.check("create")?;
        Self::connect(db, Some(&cfg), m, d, t, a)
    }
    fn destroy(&self) -> Result<()> {
        self.cfg.check("destroy")
    }
}

#[cfg(feature = "orig_044")]
unsafe impl VTabCursor for ErrCur {
    fn filter(&mut self, _: c_int, _: Option<&CStr>, _: &Filters<'_>) -> Result<()> {
        self.done = false;
        self.cfg.check("filter")
    }
    fn next(&mut self) -> Result<()> {
        self.done = true;
        self.cfg.check("next")
    }
    fn eof(&self) -> bool {
        self.done
    }
    fn column(&self, ctx: &mut Context, _: c_int) -> Result<()> {
        ctx.set_result(42i64)?;
        self.cfg.check("column")
    }
    fn rowid(&self) -> Result<i64> {
        self.cfg.check("rowid")?;
        Ok(1)
    }
}

#[cfg(not(feature = "orig_044"))]
impl VTabCursor for ErrCur {
    fn filter(&mut self, _: c_int, _: Option<&str>, _: &Filters<'_>) -> Result<()> {
        self.done = false;
        self.cfg.check("filter")
    }
    fn next(&mut self) -> Result<()> {
        self.done = true;
        self.cfg.check("next")
    }
    fn eof(&self) -> bool {
        self.done
    }
    fn column(&self, ctx: &mut Context<'_>, _: c_int) -> Result<()> {
        ctx.set_result(42i64)?;
        self.cfg.check("column")
    }
    fn rowid(&self) -> Result<i64> {
        self.cfg.check("rowid")?;
        Ok(1)
    }
}

fn stack_cases() -> Vec<(&'static str, String, String, i64)> {
    let nest = |n: usize, open: &str, mid: &str, close: &str| open.repeat(n) + mid + &close.repeat(n);
    let views: String = (1..200)
        .map(|i| format!("CREATE VIEW v{i} AS SELECT a FROM v{} WHERE a > {i};", i - 1))
        .collect();
    let ors: String = (0..990).map(|i| format!(" OR (a = {i} AND b = 1)")).collect();
    let long = |w: &str| format!("replace(hex(zeroblob(4000)), '00', '{w}')");
    vec![
        ("add998", String::new(), format!("SELECT {}", nest(998, "", "1", "+1")), 999),
        ("and990", String::new(), format!("SELECT {}", nest(990, "", "1", " AND 1=1")), 1),
        ("or990", "CREATE TABLE t(a, b); CREATE INDEX i ON t(a)".into(), format!("SELECT count(*) FROM t WHERE a = 0{ors}"), 0),
        ("par900", String::new(), format!("SELECT {}", nest(900, "(", "1", ")")), 1),
        ("not900", String::new(), format!("SELECT {}", nest(900, "NOT ", "1", "")), 1),
        ("neg450", String::new(), format!("SELECT {}", nest(450, "-(", "1", ")")), 1),
        ("case300", String::new(), format!("SELECT {}", nest(300, "CASE WHEN 1 THEN ", "1", " END")), 1),
        ("abs450", String::new(), format!("SELECT {}", nest(450, "abs(", "1", ")")), 1),
        ("subq42", String::new(), format!("SELECT {}", nest(42, "(SELECT ", "1", ")")), 1),
        ("exists42", String::new(), format!("SELECT {}", nest(42, "EXISTS(SELECT ", "1", ")")), 1),
        ("from120", String::new(), nest(120, "SELECT * FROM (", "SELECT 1", ")"), 1),
        ("union499", String::new(), nest(499, "", "SELECT 1", " UNION ALL SELECT 1"), 1),
        ("except499", String::new(), nest(499, "", "SELECT 1", " EXCEPT SELECT 2"), 1),
        ("views199", format!("CREATE TABLE t(a); CREATE VIEW v0 AS SELECT a FROM t;{views}"), "SELECT count(*) FROM v199".into(), 0),
        ("json1000", String::new(), format!("SELECT length(json('{}'))", nest(1000, "[", "", "]")), 2000),
        ("jsonb999", String::new(), format!("SELECT length(json(jsonb('{}')))", nest(999, "{\"a\":", "1", "}")), 5995),
        ("jpatch990", String::new(), format!("SELECT length(json_patch('{}','{}'))", nest(990, "{\"a\":", "1", "}"), nest(990, "{\"a\":", "2", "}")), 5941),
        ("jtree990", String::new(), format!("SELECT count(*) FROM json_tree('{}')", nest(990, "[", "", "]")), 990),
        (
            "trig990",
            "PRAGMA recursive_triggers=ON; CREATE TABLE t(a); CREATE TRIGGER r AFTER INSERT ON t WHEN new.a < 990 BEGIN INSERT INTO t VALUES (new.a+1); END; INSERT INTO t VALUES (1)".into(),
            "SELECT count(*) FROM t".into(),
            990,
        ),
        ("joins63", "CREATE TABLE t(a)".into(), format!("SELECT count(*) FROM t{}", " NATURAL JOIN (SELECT a FROM t)".repeat(63)), 0),
        ("like4000", String::new(), format!("SELECT {} LIKE {} || 'b'", long("aa"), long("%a")), 0),
        ("glob4000", String::new(), format!("SELECT {} GLOB {} || 'b'", long("aa"), long("*a")), 0),
    ]
}

fn run_stack_suite(stack_bytes: usize) -> String {
    let mut results = Vec::new();
    for (name, setup, query, expected) in stack_cases() {
        let res = std::thread::Builder::new()
            .name(name.into())
            .stack_size(stack_bytes)
            .spawn(move || {
                let db = Connection::open_in_memory().unwrap();
                if !setup.is_empty() {
                    db.execute_batch(&setup).unwrap();
                }
                let got: i64 = db.query_row(&query, [], |r| r.get(0)).unwrap();
                assert_eq!(got, expected, "{name}");
                got
            })
            .unwrap()
            .join();
        results.push(match res {
            Ok(v) => format!("{name}={v}"),
            Err(_) => format!("{name}=PANIC"),
        });
    }
    results.join(" ; ")
}

pub fn run(case: &str, _dir: &Path) -> Result<Option<String>> {
    let out = match case {
        "vtab_error_texts_all_methods" => {
            let mut parts = Vec::new();
            for method in ["create", "best_index", "open", "filter", "next", "column", "rowid", "destroy"] {
                for kind in ["plain", "empty", "nul", "long", "none_msg", "empty_msg"] {
                    let c = memory()?;
                    c.create_module(
                        c"etab",
                        const { &Module::<ErrTab>::read_only_module() },
                        Some(ErrCfg { method, kind }),
                    )?;
                    let sql = if method == "destroy" {
                        "CREATE VIRTUAL TABLE v USING etab; DROP TABLE v"
                    } else if method == "rowid" {
                        "CREATE VIRTUAL TABLE v USING etab; SELECT rowid FROM v LIMIT 1"
                    } else {
                        "CREATE VIRTUAL TABLE v USING etab; SELECT sum(a) FROM v"
                    };
                    let r = val(c.execute_batch(sql));
                    parts.push(format!("{method}/{kind}={r}"));
                }
            }
            parts.join(" ; ")
        }
        "vtab_error_toobig_nomem_column" => {
            let mut parts = Vec::new();
            for method in ["best_index", "filter", "column"] {
                for kind in ["toobig", "nomem"] {
                    let c = memory()?;
                    c.create_module(
                        c"etab",
                        const { &Module::<ErrTab>::read_only_module() },
                        Some(ErrCfg { method, kind }),
                    )?;
                    let r = val(c.execute_batch("CREATE VIRTUAL TABLE v USING etab; SELECT a FROM v LIMIT 1"));
                    parts.push(format!("{method}/{kind}={r}"));
                }
            }
            parts.join(" ; ")
        }
        "vtab_rhs_value_and_collation_bounds" => {
            let c = memory()?;
            c.create_module(
                c"etab",
                const { &Module::<ErrTab>::read_only_module() },
                Some(ErrCfg {
                    method: "rhs_bounds",
                    kind: "plain",
                }),
            )?;
            c.execute_batch("CREATE VIRTUAL TABLE v USING etab")?;
            let r1 = val(c.query_row("SELECT a FROM v WHERE a = 123", [], |r| r.get::<_, i64>(0)));
            let r2 = val(c.query_row("SELECT a FROM v", [], |r| r.get::<_, i64>(0)));
            format!("with_where={r1} ; no_where={r2}")
        }
        "stack_sql_limits_2mb" => run_stack_suite(2 << 20),
        "stack_sql_limits_1mb" => run_stack_suite(1 << 20),
        "stack_ordinary_256kb" => {
            let res = std::thread::Builder::new()
                .stack_size(256 << 10)
                .spawn(|| {
                    let c = Connection::open_in_memory().unwrap();
                    c.execute_batch(
                        "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT, n INT);
                         WITH RECURSIVE a(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM a WHERE i<200)
                         INSERT INTO t SELECT i, 'row_' || i, i*3 FROM a;",
                    )
                    .unwrap();
                    let s: i64 = c
                        .query_row("SELECT sum(n) FROM t WHERE v LIKE 'row_%' AND id > 10", [], |r| r.get(0))
                        .unwrap();
                    format!("ok={s}")
                })
                .unwrap()
                .join()
                .unwrap();
            res
        }
        "stack_cte_savepoint_check_generated" => {
            let res = std::thread::Builder::new()
                .stack_size(1 << 20)
                .spawn(|| {
                    let c = Connection::open_in_memory().unwrap();
                    let cte: i64 = c
                        .query_row(
                            "WITH RECURSIVE cnt(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM cnt WHERE x < 50000) SELECT sum(x) FROM cnt",
                            [],
                            |r| r.get(0),
                        )
                        .unwrap();
                    let mut sp = String::from("CREATE TABLE s(a INT);");
                    for i in 0..300 {
                        sp.push_str(&format!("SAVEPOINT p{i}; INSERT INTO s VALUES ({i});"));
                    }
                    sp.push_str("ROLLBACK TO p150; RELEASE p0;");
                    c.execute_batch(&sp).unwrap();
                    let s_cnt: i64 = c.query_row("SELECT count(*), sum(a) FROM s", [], |r| Ok(r.get::<_, i64>(0)? * 100000 + r.get::<_, i64>(1)?)).unwrap();
                    let mut gen = String::from("CREATE TABLE g(c0 INT");
                    for i in 1..40 {
                        gen.push_str(&format!(", c{i} INT GENERATED ALWAYS AS (c{} + 1) VIRTUAL", i - 1));
                    }
                    gen.push_str("); INSERT INTO g(c0) VALUES (1);");
                    c.execute_batch(&gen).unwrap();
                    let g39: i64 = c.query_row("SELECT c39 FROM g", [], |r| r.get(0)).unwrap();
                    let checks = (0..400).map(|i| format!("x != -{i}")).collect::<Vec<_>>().join(" AND ");
                    c.execute_batch(&format!("CREATE TABLE chk(x INT CHECK({checks})); INSERT INTO chk VALUES (5);"))
                        .unwrap();
                    let c_val: i64 = c.query_row("SELECT x FROM chk", [], |r| r.get(0)).unwrap();
                    format!("cte={cte} sp={s_cnt} g39={g39} chk={c_val}")
                })
                .unwrap()
                .join()
                .unwrap();
            res
        }
        "stack_panic_unwind_cleanup" => {
            let res = std::thread::Builder::new()
                .stack_size(1 << 20)
                .spawn(|| {
                    let c = Connection::open_in_memory().unwrap();
                    c.create_scalar_function("boom", 1, rusqlite::functions::FunctionFlags::default(), |_| -> Result<i64> {
                        panic!("user_boom");
                    })
                    .unwrap();
                    let r1 = val(c.query_row("SELECT boom(1)", [], |r| r.get::<_, i64>(0)));
                    let r2 = val(c.query_row("SELECT 42", [], |r| r.get::<_, i64>(0)));
                    let r3 = caught(|| {
                        let c2 = Connection::open_in_memory().unwrap();
                        c2.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1)").unwrap();
                        panic!("thread_boom");
                    });
                    let r4 = val(c.query_row("SELECT 99", [], |r| r.get::<_, i64>(0)));
                    format!("r1={r1} r2={r2} r3={r3} r4={r4}")
                })
                .unwrap()
                .join()
                .unwrap();
            res
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}
