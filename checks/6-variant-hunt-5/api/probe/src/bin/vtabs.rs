//! Virtual tables written by a program: what the planner's and the cursor's
//! functions tell and take at their edges, and how errors arrive. One module
//! whose behaviour the case's name (its Aux) chooses.
//! `unsafe` below: rusqlite's traits are unsafe; the structs begin with
//! SQLite's base structs, as rusqlite asks.
#[path = "../util.rs"]
mod util;

use rusqlite::types::Value;
use rusqlite::vtab::{
    Context, CreateVTab, Filters, IndexInfo, Inserts, Module, UpdateVTab, Updates, VTab,
    VTabConnection, VTabCursor, VTabKind,
};
use rusqlite::{ffi, types::ValueRef, Connection, Error, Result};
use std::borrow::Cow;
use std::ffi::{c_int, CStr};
use std::path::Path;
use std::rc::Rc;
use std::sync::Mutex;
use util::*;

static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn say(s: impl Into<String>) {
    SAID.lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(s.into());
}

fn said() -> String {
    let v = std::mem::take(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()));
    format!("[{}]", v.join(" | "))
}

fn code(n: i32, m: Option<&str>) -> Error {
    Error::SqliteFailure(ffi::Error::new(n), m.map(str::to_owned))
}

/// The error that the step `at` of the module gives in this mode, if any.
fn fails(mode: &str, at: &str) -> Result<()> {
    let Some(kind) = mode.strip_prefix(at) else {
        return Ok(());
    };
    Err(match kind {
        "_empty" => Error::ModuleError(String::new()),
        "_nul" => Error::ModuleError("a\0b".to_string()),
        "_text" => Error::ModuleError("mine".to_string()),
        "_code" => code(19, None),
        "_code_text" => code(787, Some("mine")),
        "_toobig" => code(18, None),
        "_nomem" => code(7, None),
        "_other" => Error::InvalidQuery,
        "_unwinds" => panic!("in the module"),
        _ => return Ok(()),
    })
}

#[repr(C)]
struct Tab {
    #[cfg(not(feature = "ox"))]
    base: ffi::sqlite3_vtab,
    mode: String,
}

#[repr(C)]
struct Cursor {
    #[cfg(not(feature = "ox"))]
    base: ffi::sqlite3_vtab_cursor,
    mode: String,
    row: i64,
}

impl Drop for Tab {
    fn drop(&mut self) {
        say("table dropped");
    }
}

impl Drop for Cursor {
    fn drop(&mut self) {
        say("cursor dropped");
    }
}

fn table(mode: Option<&String>) -> Result<(Cow<'static, CStr>, Tab)> {
    let mode = mode.cloned().unwrap_or_default();
    fails(&mode, "connect")?;
    let sql = if mode == "bad_schema" {
        c"CREATE TABLE x("
    } else {
        c"CREATE TABLE x(a INTEGER, b TEXT COLLATE NOCASE, h HIDDEN)"
    };
    Ok((
        Cow::Borrowed(sql),
        Tab {
            #[cfg(not(feature = "ox"))]
            base: ffi::sqlite3_vtab::default(),
            mode,
        },
    ))
}

fn describe(info: &IndexInfo) -> String {
    let mut v = Vec::new();
    for (i, k) in info.constraints().enumerate() {
        let op = format!("{:?}", k.operator()).replace("SQLITE_INDEX_CONSTRAINT_", "");
        let rhs = val(info.rhs_value(i).map(|v| v.map(|v| v.data_type())));
        let coll = val(info.collation(i));
        let is_in = val(info.is_in_constraint(i));
        let usable = k.is_usable();
        v.push(format!("{} {op} {usable} {rhs} {coll} {is_in}", k.column()));
    }
    let n = info.num_of_order_by();
    for o in info.order_bys() {
        v.push(format!("by {} {}", o.column(), o.is_order_by_desc()));
    }
    v.push(format!("{n} {:?} {:x}", info.distinct(), info.col_used()));
    v.join(", ")
}

fn plan(mode: &str, info: &mut IndexInfo) -> Result<bool> {
    fails(mode, "plan")?;
    match mode {
        "rhs_out_of_range" => drop(info.rhs_value(9)?),
        "collation_out_of_range" => drop(info.collation(9)?.len()),
        "in_out_of_range" => {
            let a = val(info.is_in_constraint(9));
            say(format!("{a} {}", val(info.set_in_constraint(9, true))));
        }
        "usage_out_of_range" => info.constraint_usage(9).set_omit(true),
        "index_text_with_nul" => drop(info.set_idx_str("a\0b")),
        "index_text_empty" => drop(info.set_idx_str("")),
        "index_text_not_utf8" => info.set_idx_cstr(c"\xff\xfe"),
        "index_text_twice" => {
            drop(info.set_idx_str("one"));
            info.set_idx_cstr(c"two");
            drop(info.set_idx_str("three"));
        }
        "index_number" => info.set_idx_num(c_int::MIN),
        "describe" => say(describe(info)),
        "argument_gap" => info.constraint_usage(0).set_argv_index(2),
        "argument_twice" => {
            info.constraint_usage(0).set_argv_index(1);
            info.constraint_usage(1).set_argv_index(1);
        }
        "no_plan" => return Ok(false),
        "in_all_at_once" => {
            let n = info.constraints().count();
            let mut next = 1;
            for i in 0..n {
                let k = val(info.set_in_constraint(i, true));
                say(k);
                info.constraint_usage(i).set_argv_index(next);
                info.constraint_usage(i).set_omit(true);
                next += 1;
            }
        }
        "costs" => {
            info.set_estimated_cost(f64::NAN);
            info.set_estimated_rows(-5);
            info.set_order_by_consumed(true);
        }
        _ => {}
    }
    Ok(true)
}

fn filter(mode: &str, num: c_int, text: Option<Vec<u8>>, args: &Filters<'_>) -> Result<()> {
    let text = text.map(|t| t.escape_ascii().to_string());
    if mode.starts_with("index_") {
        say(format!("filter {num} {text:?}"));
    }
    if mode == "in_all_at_once" {
        use rusqlite::fallible_streaming_iterator::FallibleStreamingIterator;
        for i in 0..args.len() {
            let mut one = Vec::new();
            match args.in_values(i) {
                Err(e) => one.push(full(&e)),
                Ok(mut list) => loop {
                    match list.next() {
                        Ok(Some(v)) => one.push(format!("{:?}", v.get_raw())),
                        Ok(None) => break,
                        Err(e) => {
                            one.push(full(&e));
                            break;
                        }
                    }
                },
            }
            say(one.join(","));
        }
    }
    fails(mode, "filter")
}

/// (`set_result` before the error of a case `column_*`: a message of the
/// error must win over it)
fn column(mode: &str, ctx: &mut Context, row: i64, i: c_int) -> Result<()> {
    if mode == "no_change" && ctx.no_change() {
        return Ok(());
    }
    if mode.starts_with("column") {
        ctx.set_result("already set")?;
        fails(mode, "column")?;
    }
    match i {
        0 => ctx.set_result(row),
        1 if mode == "result_not_set" => Ok(()),
        1 => ctx.set_result(format!("r{row}")),
        _ => ctx.set_result(None::<i64>),
    }
}

macro_rules! cursor_methods {
    () => {
        fn next(&mut self) -> Result<()> {
            self.row += 1;
            if self.row == 2 {
                fails(&self.mode, "next")?;
            }
            Ok(())
        }
        fn eof(&self) -> bool {
            self.row > 3
        }
        fn column(&self, ctx: &mut Context, i: c_int) -> Result<()> {
            column(&self.mode, ctx, self.row, i)
        }
        fn rowid(&self) -> Result<i64> {
            fails(&self.mode, "rowid")?;
            Ok(self.row)
        }
    };
}

fn cursor(mode: &str) -> Result<Cursor> {
    fails(mode, "open")?;
    Ok(Cursor {
        #[cfg(not(feature = "ox"))]
        base: ffi::sqlite3_vtab_cursor::default(),
        mode: mode.to_string(),
        row: 1,
    })
}

#[cfg(feature = "ox")]
impl VTab for Tab {
    type Aux = String;
    type Cursor = Cursor;
    fn connect(
        _: &mut VTabConnection<'_>,
        aux: Option<&String>,
        _: &[u8],
        _: &[u8],
        _: &[u8],
        _: &[&[u8]],
    ) -> Result<(Cow<'static, CStr>, Self)> {
        table(aux)
    }
    fn best_index(&self, info: &mut IndexInfo) -> Result<bool> {
        plan(&self.mode, info)
    }
    fn open(&mut self) -> Result<Cursor> {
        cursor(&self.mode)
    }
}

#[cfg(not(feature = "ox"))]
unsafe impl Send for Tab {}

#[cfg(not(feature = "ox"))]
unsafe impl VTab for Tab {
    type Aux = String;
    type Cursor<'a> = Cursor;
    fn connect(
        _: &mut VTabConnection,
        aux: Option<&String>,
        _: &str,
        _: &str,
        _: &str,
        _: &[&str],
    ) -> Result<(Cow<'static, CStr>, Self)> {
        table(aux)
    }
    fn best_index(&self, info: &mut IndexInfo) -> Result<bool> {
        plan(&self.mode, info)
    }
    fn open(&self) -> Result<Cursor> {
        cursor(&self.mode)
    }
}

#[cfg(feature = "ox")]
impl VTabCursor for Cursor {
    fn filter(&mut self, num: c_int, text: Option<&str>, args: &Filters<'_>) -> Result<()> {
        self.row = 1;
        filter(&self.mode, num, text.map(|s| s.as_bytes().to_vec()), args)
    }
    cursor_methods!();
}

#[cfg(not(feature = "ox"))]
unsafe impl VTabCursor for Cursor {
    fn filter(&mut self, num: c_int, text: Option<&CStr>, args: &Filters<'_>) -> Result<()> {
        self.row = 1;
        filter(&self.mode, num, text.map(|s| s.to_bytes().to_vec()), args)
    }
    cursor_methods!();
}

impl CreateVTab for Tab {
    const KIND: VTabKind = VTabKind::Default;
    fn destroy(&self) -> Result<()> {
        say("destroy");
        fails(&self.mode, "destroy")
    }
}

impl UpdateVTab for Tab {
    fn delete(&mut self, arg: ValueRef<'_>) -> Result<()> {
        say(format!("delete {arg:?}"));
        fails(&self.mode, "write")
    }
    fn insert(&mut self, args: &Inserts<'_>) -> Result<i64> {
        let v: Vec<String> = (0..args.len())
            .map(|i| format!("{:?}", args[i].get_raw()))
            .collect();
        say(format!("insert {}", v.join(",")));
        fails(&self.mode, "write")?;
        Ok(77)
    }
    fn update(&mut self, args: &Updates<'_>) -> Result<()> {
        let mut v = Vec::new();
        for i in 0..args.len() {
            v.push(format!("{:?}/{}", args[i].get_raw(), args.no_change(i)));
        }
        say(format!("update {}", v.join(",")));
        fails(&self.mode, "write")
    }
}

const MODULE: Module<Tab> = Module::update_module();

fn with(mode: &str) -> Result<Connection> {
    let c = memory()?;
    c.create_module("m", &MODULE, Some(mode.to_string()))?;
    Ok(c)
}

/// Runs a statement and gives its rows, or the error where they end.
fn rows(c: &Connection, sql: &str) -> String {
    let mut v = Vec::new();
    let r = (|| -> Result<()> {
        let mut s = c.prepare(sql)?;
        let n = s.column_count();
        let mut rows = s.query([])?;
        while let Some(r) = rows.next()? {
            let one: Result<Vec<String>> = (0..n)
                .map(|i| r.get::<_, Value>(i).map(|v| format!("{v:?}")))
                .collect();
            v.push(one?.join(","));
        }
        Ok(())
    })();
    if let Err(e) = r {
        v.push(full(&e));
    }
    v.join(" ")
}

const PLANS: &[&str] = &[
    "SELECT a FROM v WHERE a = 2 AND b > 'x' AND h IS NULL",
    "SELECT a FROM v WHERE a IN (1, 2) AND b LIKE 'r%' AND b GLOB 'r*'",
    "SELECT a FROM v WHERE a IS NOT NULL AND a <> 2 AND a IS 1 AND a IS NOT 5",
    "SELECT a FROM v ORDER BY a DESC, b LIMIT 2 OFFSET 1",
    "SELECT DISTINCT a FROM v ORDER BY a",
    "SELECT DISTINCT a, b FROM v",
    "SELECT a, count(*) FROM v GROUP BY a",
    "SELECT a FROM v WHERE rowid = 2",
    "SELECT v.a FROM v JOIN v w ON v.a = w.a AND w.b = 'r1' COLLATE BINARY",
    "SELECT a FROM v(5)",
    "SELECT count(*) FROM v WHERE a BETWEEN ?1 AND 3 AND b REGEXP 'x'",
];

fn module(case: &str) -> Result<String> {
    let c = with(case)?;
    let made = val(c.execute_batch("CREATE VIRTUAL TABLE v USING m"));
    let mut v = vec![format!("made={made}")];
    match case {
        "describe" => {
            c.create_scalar_function(
                "regexp",
                2,
                rusqlite::functions::FunctionFlags::SQLITE_UTF8,
                |_| Ok(true),
            )?;
            for sql in PLANS {
                v.push(rows(&c, sql));
                v.push(said());
            }
        }
        "in_all_at_once" => {
            for list in [
                "(3, 1, 2)",
                "(1)",
                "(SELECT 1 WHERE 0)",
                "(NULL, 2, 'x', x'00')",
            ] {
                v.push(rows(&c, &format!("SELECT a FROM v WHERE a IN {list}")));
                v.push(said());
            }
            v.push(rows(&c, "SELECT a FROM v WHERE a = 2"));
        }
        "no_change" | "write_text" | "write_empty" | "write_nul" | "write_code"
        | "write_code_text" | "write_unwinds" => {
            for sql in [
                "INSERT INTO v(a, b, h) VALUES(5, 'x', x'00')",
                "INSERT INTO v(rowid, a) VALUES(9, 5)",
                "INSERT OR REPLACE INTO v(a) VALUES(5)",
                "UPDATE v SET b = 'y' WHERE a = 2",
                "UPDATE v SET rowid = 8 WHERE a = 2",
                "DELETE FROM v WHERE a = 3",
                "DELETE FROM v",
            ] {
                v.push(val(c.execute(sql, [])));
                v.push(said());
            }
            v.push(c.last_insert_rowid().to_string());
        }
        _ => {
            v.push(rows(&c, "SELECT a, b, rowid FROM v"));
            v.push(rows(&c, "SELECT a FROM v WHERE a >= 1 AND b >= 'r2'"));
            v.push(val(c.execute_batch("SELECT 1")));
        }
    }
    v.push(said());
    v.push(val(c.execute_batch("DROP TABLE IF EXISTS v")));
    v.push(said());
    v.push(val(c.close().map_err(|(_, e)| e)));
    v.push(said());
    Ok(v.join(" ; "))
}

fn others(case: &str) -> Result<Option<String>> {
    let c = memory()?;
    Ok(Some(match case {
        "text_helpers" => {
            use rusqlite::vtab::{dequote, escape_double_quote, parse_boolean};
            let mut v = Vec::new();
            for s in [
                "",
                "'",
                "''",
                "'a'",
                "'a''b'",
                "'a'b'",
                "\"a\"\"b\"",
                "[a]",
                "[a]]b]",
                "`a``b`",
                "'a\"",
                "\u{e9}",
                "'\u{e9}'",
                " 'a' ",
                "[a'",
            ] {
                v.push(format!("{:?} {:?}", dequote(s), escape_double_quote(s)));
            }
            for s in [
                "yes", "ON", "True", "1", "no", "oFF", "false", "0", "", "2", " 1",
            ] {
                v.push(format!("{:?}", parse_boolean(s)));
            }
            v.join(" ")
        }
        "array_values" => {
            rusqlite::vtab::array::load_module(&c)?;
            let a = Rc::new(vec![
                Value::Null,
                Value::Integer(i64::MIN),
                Value::Real(2.5),
                Value::Text("a\0b".to_string()),
                Value::Blob(vec![]),
                Value::Blob(vec![0, 1]),
            ]);
            let sql =
                "SELECT group_concat(rowid || typeof(value) || hex(value), ' ') FROM rarray(?1)";
            let one = |r: &rusqlite::Row<'_>| r.get::<_, Option<String>>(0);
            let mut s = c.prepare(sql)?;
            let mut v = vec![val(s.query_row([a.clone()], one))];
            v.push(val(s.query_row([Rc::new(Vec::<Value>::new())], one)));
            v.push(val(s.query_row([5], one)));
            v.push(val(s.query_row([a.clone()], one)));
            s.raw_bind_parameter(1, a.clone())?;
            s.clear_bindings();
            let mut rows = s.raw_query();
            v.push(val(rows.next().map(|r| r.map(|r| val(one(r))))));
            drop(rows);
            v.push(val(c.query_row("SELECT count(*) FROM rarray", [], |r| {
                r.get::<_, i64>(0)
            })));
            v.push(val(c.query_row(
                "SELECT count(*) FROM rarray(1, 2)",
                [],
                |r| r.get::<_, i64>(0),
            )));
            let two = "SELECT count(*) FROM rarray(?1) x, rarray(?2) y WHERE x.value IS y.value";
            v.push(val(c.query_row(two, (a.clone(), a), |r| r.get::<_, i64>(0))));
            v.join(" ; ")
        }
        "series_edges" => {
            rusqlite::vtab::series::load_module(&c)?;
            let mut v = Vec::new();
            for args in [
                "(1, 3)",
                "(3, 1)",
                "(3, 1, -1)",
                "(1, 3, 0)",
                "(9223372036854775805, 9223372036854775807)",
                "(9223372036854775805, 9223372036854775807, 2)",
                "(-9223372036854775808, -9223372036854775807, -1)",
                "(NULL, 3)",
                "(1, NULL)",
                "(1, 3, NULL)",
                "('1', 3)",
                "(1.5, 3)",
                "(1)  LIMIT 2",
                "  LIMIT 2",
                "(1, 9) WHERE value > 7",
                "(1, 9, 4) ORDER BY value DESC",
            ] {
                v.push(rows(
                    &c,
                    &format!(
                        "SELECT * FROM (SELECT value, rowid FROM generate_series{args}) LIMIT 20"
                    ),
                ));
            }
            v.join(" ; ")
        }
        _ => return Ok(None),
    }))
}

fn run(case: &str, _: &Path) -> Result<Option<String>> {
    if let Some(mode) = case.strip_prefix("module_") {
        return module(mode).map(Some);
    }
    others(case)
}

fn main() {
    main_with(run);
}
