//! rusqlite's own test tests/vtab.rs: a virtual table declared outside the
//! crate.
use rusqlite::vtab::{
    sqlite3_vtab, sqlite3_vtab_cursor, Context, Filters, IndexInfo, Module, VTab, VTabConnection,
    VTabCursor,
};
use rusqlite::{Connection, Result};
use std::borrow::Cow;
use std::ffi::{c_int, CStr};

const MODULE: Module<DummyTab> = Module::eponymous_only_module();

#[repr(C)]
struct DummyTab {
    base: sqlite3_vtab,
}

unsafe impl Send for DummyTab {}

unsafe impl VTab for DummyTab {
    type Aux = ();
    type Cursor<'a> = DummyTabCursor;

    fn connect(
        _: &mut VTabConnection,
        _: Option<&()>,
        _: &str,
        _: &str,
        _: &str,
        _: &[&str],
    ) -> Result<(Cow<'static, CStr>, Self)> {
        let vtab = Self {
            base: sqlite3_vtab::default(),
        };
        Ok((Cow::Borrowed(c"CREATE TABLE x(value)"), vtab))
    }

    fn best_index(&self, info: &mut IndexInfo) -> Result<bool> {
        info.set_estimated_cost(1.);
        Ok(true)
    }

    fn open(&self) -> Result<DummyTabCursor> {
        Ok(DummyTabCursor::default())
    }
}

#[derive(Default)]
#[repr(C)]
struct DummyTabCursor {
    base: sqlite3_vtab_cursor,
    row_id: i64,
}

unsafe impl VTabCursor for DummyTabCursor {
    fn filter(&mut self, _: c_int, _: Option<&CStr>, _: &Filters<'_>) -> Result<()> {
        self.row_id = 1;
        Ok(())
    }

    fn next(&mut self) -> Result<()> {
        self.row_id += 1;
        Ok(())
    }

    fn eof(&self) -> bool {
        self.row_id > 1
    }

    fn column(&self, ctx: &mut Context, _: c_int) -> Result<()> {
        ctx.set_result(self.row_id)
    }

    fn rowid(&self) -> Result<i64> {
        Ok(self.row_id)
    }
}

fn main() -> Result<()> {
    let db = Connection::open_in_memory()?;
    db.create_module::<DummyTab, _>(c"dummy", &MODULE, None)?;
    let n: i32 = db.query_row("SELECT * FROM dummy()", [], |r| r.get(0))?;
    println!("{n}");
    Ok(())
}
