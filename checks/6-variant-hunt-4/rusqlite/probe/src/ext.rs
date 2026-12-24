//! Automatic extensions and a virtual table that is told of transactions.
//! rusqlite's traits are unsafe and need C's structs as first fields;
//! ox-rusqlite's are safe (feature "ox"). What the callbacks do is the same.
use crate::util::*;
use rusqlite::functions::{Context as FnContext, FunctionFlags};
use rusqlite::hooks::Action;
use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::types::ValueRef;
use rusqlite::vtab::{
    Context, CreateVTab, Filters, IndexInfo, Inserts, Module, TransactionVTab, UpdateVTab, Updates,
    VTab, VTabConnection, VTabCursor, VTabKind,
};
use rusqlite::{Connection, Error, Result};
use std::borrow::Cow;
use std::ffi::CStr;
use std::sync::Mutex;

/// What the callbacks saw, in order.
static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn saw(s: String) {
    SEEN.lock().unwrap().push(s);
}

fn seen() -> String {
    format!("[{}]", std::mem::take(&mut *SEEN.lock().unwrap()).join(" "))
}

// ---- automatic extensions

fn tracing(mut c: Connection) -> Result<()> {
    c.trace_v2(
        TraceEventCodes::SQLITE_TRACE_STMT | TraceEventCodes::SQLITE_TRACE_ROW,
        Some(|e: TraceEvent<'_>| match e {
            TraceEvent::Stmt(_, sql) => saw(format!("stmt({sql})")),
            _ => saw("row".to_string()),
        }),
    )
}

fn progressing(mut c: Connection) -> Result<()> {
    c.progress_handler(
        1000,
        Some(|| {
            saw("p".to_string());
            false
        }),
    )
}

fn limiting(mut c: Connection) -> Result<()> {
    c.progress_handler(1000, Some(|| true))
}

fn hooking(mut c: Connection) -> Result<()> {
    c.update_hook(Some(|_: Action, _: &str, t: &str, id: i64| {
        saw(format!("update({t},{id})"))
    }))?;
    c.commit_hook(Some(|| {
        saw("commit".to_string());
        false
    }))?;
    c.busy_timeout(ms(77))?;
    c.create_collation("rev", |a: &str, b: &str| b.cmp(a))?;
    c.create_scalar_function(
        "seven",
        0,
        FunctionFlags::SQLITE_UTF8,
        |_: &mut FnContext<'_>| -> Result<i64> { Ok(7) },
    )?;
    c.execute_batch("CREATE TEMP TABLE made(x); INSERT INTO made VALUES(1)")
}

fn failing(_: Connection) -> Result<()> {
    Err(Error::InvalidQuery)
}

fn panicking(_: Connection) -> Result<()> {
    panic!("boom")
}

#[cfg(feature = "ox")]
macro_rules! register {
    ($f:path) => {
        rusqlite::auto_extension::register_auto_extension($f)
    };
}

#[cfg(not(feature = "ox"))]
macro_rules! register {
    ($f:path) => {{
        unsafe extern "C" fn raw(
            db: *mut rusqlite::ffi::sqlite3,
            message: *mut *mut std::ffi::c_char,
            _: *const rusqlite::ffi::sqlite3_api_routines,
        ) -> std::ffi::c_int {
            unsafe { rusqlite::auto_extension::init_auto_extension(db, message, $f) }
        }
        unsafe { rusqlite::auto_extension::register_auto_extension(raw) }
    }};
}

const LOOP: &str = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<3000)
                    SELECT sum(i) FROM n";

fn auto(name: &str, db: &str) -> Result<Option<String>> {
    create(db)?;
    Ok(Some(match name {
        "trace" | "trace_replaced" => {
            register!(tracing)?;
            let mut c = open(db)?;
            if name == "trace_replaced" {
                c.trace_v2(
                    TraceEventCodes::SQLITE_TRACE_STMT,
                    Some(|_: TraceEvent<'_>| saw("other".to_string())),
                )?;
            }
            c.execute("INSERT INTO t(x) VALUES('n')", [])?;
            let r = val(int(&c, "SELECT count(*) FROM t"));
            format!("{r} {}", seen())
        }
        "progress" | "progress_then_interrupt_handle" => {
            register!(progressing)?;
            let c = open(db)?;
            let h = name.contains("handle").then(|| c.get_interrupt_handle());
            int(&c, LOOP)?;
            drop(h);
            seen()
        }
        "progress_removed" => {
            register!(limiting)?;
            let mut c = open(db)?;
            let limited = val(int(&c, LOOP));
            c.progress_handler(0, None::<fn() -> bool>)?;
            format!("{limited} then {}", val(int(&c, LOOP)))
        }
        "hooks" => {
            register!(hooking)?;
            let c = open(db)?;
            seen();
            c.execute("INSERT INTO t(x) VALUES('n')", [])?;
            let hooks = seen();
            let x = val(
                c.query_row("SELECT x FROM t ORDER BY x COLLATE rev", [], |r| {
                    r.get::<_, String>(0)
                }),
            );
            format!(
                "{hooks} {x} seven={} temp={} timeout={}",
                val(int(&c, "SELECT seven()")),
                val(int(&c, "SELECT count(*) FROM made")),
                val(int(&c, "PRAGMA busy_timeout"))
            )
        }
        "error" | "panic" => {
            if name == "error" {
                register!(failing)?;
            } else {
                register!(panicking)?;
            }
            let r = match open(db) {
                Ok(_) => "opened".to_string(),
                Err(e) => format!("{} {e}", err(&e)),
            };
            rusqlite::auto_extension::reset_auto_extension();
            format!("{r} after_reset rows={}", count(&open(db)?))
        }
        _ => return Ok(None),
    }))
}

// ---- a virtual table that only records its calls

#[repr(C)]
struct Tab {
    #[cfg(not(feature = "ox"))]
    #[allow(dead_code)]
    base: rusqlite::ffi::sqlite3_vtab,
    rows: i64,
}

#[repr(C)]
struct Cursor {
    #[cfg(not(feature = "ox"))]
    #[allow(dead_code)]
    base: rusqlite::ffi::sqlite3_vtab_cursor,
}

fn table() -> Result<(Cow<'static, CStr>, Tab)> {
    let tab = Tab {
        #[cfg(not(feature = "ox"))]
        base: rusqlite::ffi::sqlite3_vtab::default(),
        rows: 0,
    };
    Ok((Cow::Borrowed(c"CREATE TABLE x(a)"), tab))
}

fn cursor() -> Result<Cursor> {
    Ok(Cursor {
        #[cfg(not(feature = "ox"))]
        base: rusqlite::ffi::sqlite3_vtab_cursor::default(),
    })
}

#[cfg(feature = "ox")]
impl VTab for Tab {
    type Aux = ();
    type Cursor = Cursor;
    fn connect(
        _: &mut VTabConnection<'_>,
        _: Option<&()>,
        _: &[u8],
        _: &[u8],
        _: &[u8],
        _: &[&[u8]],
    ) -> Result<(Cow<'static, CStr>, Self)> {
        table()
    }
    fn best_index(&self, _: &mut IndexInfo) -> Result<bool> {
        Ok(true)
    }
    fn open(&mut self) -> Result<Cursor> {
        cursor()
    }
}

#[cfg(not(feature = "ox"))]
unsafe impl Send for Tab {}

#[cfg(not(feature = "ox"))]
unsafe impl VTab for Tab {
    type Aux = ();
    type Cursor<'a> = Cursor;
    fn connect(
        _: &mut VTabConnection,
        _: Option<&()>,
        _: &str,
        _: &str,
        _: &str,
        _: &[&str],
    ) -> Result<(Cow<'static, CStr>, Self)> {
        table()
    }
    fn best_index(&self, _: &mut IndexInfo) -> Result<bool> {
        Ok(true)
    }
    fn open<'a>(&'a self) -> Result<Cursor> {
        cursor()
    }
}

#[cfg(feature = "ox")]
type IndexText<'a> = Option<&'a str>;
#[cfg(not(feature = "ox"))]
type IndexText<'a> = Option<&'a CStr>;

macro_rules! cursor_methods {
    () => {
        fn filter(&mut self, _: std::ffi::c_int, _: IndexText<'_>, _: &Filters<'_>) -> Result<()> {
            Ok(())
        }
        fn next(&mut self) -> Result<()> {
            Ok(())
        }
        fn eof(&self) -> bool {
            true
        }
        fn column(&self, _: &mut Context, _: std::ffi::c_int) -> Result<()> {
            Ok(())
        }
        fn rowid(&self) -> Result<i64> {
            Ok(0)
        }
    };
}

#[cfg(feature = "ox")]
impl VTabCursor for Cursor {
    cursor_methods!();
}

#[cfg(not(feature = "ox"))]
unsafe impl VTabCursor for Cursor {
    cursor_methods!();
}

impl CreateVTab for Tab {
    const KIND: VTabKind = VTabKind::Default;
}

impl UpdateVTab for Tab {
    fn delete(&mut self, _: ValueRef<'_>) -> Result<()> {
        Ok(())
    }
    fn insert(&mut self, args: &Inserts<'_>) -> Result<i64> {
        self.rows += 1;
        saw(format!("insert({})", args.get::<i64>(2)?));
        Ok(self.rows)
    }
    fn update(&mut self, _: &Updates<'_>) -> Result<()> {
        Ok(())
    }
}

impl TransactionVTab for Tab {
    fn begin(&mut self) -> Result<()> {
        saw("begin".to_string());
        Ok(())
    }
    fn sync(&mut self) -> Result<()> {
        saw("sync".to_string());
        Ok(())
    }
    fn commit(&mut self) -> Result<()> {
        saw("commit".to_string());
        Ok(())
    }
    fn rollback(&mut self) -> Result<()> {
        saw("rollback".to_string());
        Ok(())
    }
}

const MODULE: Module<Tab> = Module::update_module_with_tx();

fn with_table(db: &str) -> Result<Connection> {
    let c = create(db)?;
    c.create_module("recorder", &MODULE, None)?;
    c.execute_batch(
        "CREATE TABLE r(x); CREATE VIRTUAL TABLE v USING recorder;
         CREATE TRIGGER tr AFTER INSERT ON r BEGIN INSERT INTO v VALUES(new.x); END",
    )?;
    seen();
    Ok(c)
}

const BOTH: &str = "BEGIN; INSERT INTO v VALUES(5); INSERT INTO t(x) VALUES('n')";

fn vtab(name: &str, db: &str) -> Result<Option<String>> {
    let c = with_table(db)?;
    let r = match name {
        "transactions" => {
            let one = val(c.execute_batch(&format!("{BOTH}; COMMIT")));
            let two = val(c.execute_batch(&format!("{BOTH}; ROLLBACK")));
            let three = val(c.execute_batch("INSERT INTO r VALUES(6)"));
            format!("{one} {two} {three}")
        }
        "commit_waits_for_reader" => {
            c.execute_batch(BOTH)?;
            let h = later(reading(db)?, 200, "COMMIT");
            let r = val(c.execute_batch("COMMIT"));
            joined(h)?;
            r
        }
        "autocommit_waits_for_reader" => {
            let h = later(reading(db)?, 200, "COMMIT");
            let r = val(c.execute_batch("INSERT INTO r VALUES(6)"));
            joined(h)?;
            r
        }
        "returning_waits_for_reader" => {
            let h = later(reading(db)?, 200, "COMMIT");
            let r = c.query_row("INSERT INTO r VALUES(6) RETURNING x", [], |r| {
                r.get::<_, i64>(0)
            });
            joined(h)?;
            val(r)
        }
        "commit_refused_then_again" => {
            c.busy_timeout(ms(0))?;
            c.execute_batch(BOTH)?;
            let a = reading(db)?;
            let one = val(c.execute_batch("COMMIT"));
            let calls = seen();
            a.execute_batch("COMMIT")?;
            format!("{one} {calls} {}", val(c.execute_batch("COMMIT")))
        }
        "autocommit_refused" => {
            c.busy_timeout(ms(0))?;
            let _a = reading(db)?;
            val(c.execute_batch("INSERT INTO r VALUES(6)"))
        }
        "autocommit_waits_for_writer" => {
            let a = open(db)?;
            a.execute_batch("BEGIN IMMEDIATE")?;
            let h = later(a, 200, "COMMIT");
            let r = val(c.execute_batch("INSERT INTO r VALUES(6)"));
            joined(h)?;
            r
        }
        _ => return Ok(None),
    };
    let rows = val(int(&open(db)?, "SELECT count(*) FROM t"));
    let r2 = val(int(&open(db)?, "SELECT count(*) FROM r"));
    Ok(Some(format!("{r} {} t={rows} r={r2}", seen())))
}

pub fn case(name: &str, db: &str) -> Result<Option<String>> {
    let name = name.strip_prefix("control_").unwrap_or(name);
    if let Some(name) = name.strip_prefix("auto_extension_") {
        return auto(name, db);
    }
    if let Some(name) = name.strip_prefix("vtab_") {
        return vtab(name, db);
    }
    Ok(None)
}
