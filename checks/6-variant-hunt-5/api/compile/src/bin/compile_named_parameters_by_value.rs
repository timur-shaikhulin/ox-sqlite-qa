//! Named parameters whose values are not references.
use rusqlite::{Connection, Result};

fn main() -> Result<()> {
    let c = Connection::open_in_memory()?;
    let sql = "SELECT :a + :b";
    let n: i64 = c.query_row(sql, &[(":a", 1), (":b", 2)], |r| r.get(0))?;
    println!("{n}");
    Ok(())
}
