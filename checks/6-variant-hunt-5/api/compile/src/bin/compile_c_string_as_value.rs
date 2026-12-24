//! CString and &'static CStr are stored as text.
use rusqlite::{Connection, Result};
use std::ffi::CString;

fn main() -> Result<()> {
    let c = Connection::open_in_memory()?;
    let sql = "SELECT typeof(?1) || ?1 || ?2";
    let owned = CString::new("one").unwrap();
    let s: String = c.query_row(sql, (owned, c"two"), |r| r.get(0))?;
    println!("{s}");
    Ok(())
}
