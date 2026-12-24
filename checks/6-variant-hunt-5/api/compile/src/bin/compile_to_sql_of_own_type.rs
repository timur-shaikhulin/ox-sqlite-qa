//! The example of the documentation of rusqlite::types: a type of the
//! program that is stored as an integer.
use rusqlite::types::{Assign, FromSql, FromSqlResult, ToSql, ValueRef};
use rusqlite::{Connection, Result};

#[derive(Debug)]
struct Seconds(i64);

impl FromSql for Seconds {
    fn column_result(value: ValueRef) -> FromSqlResult<Self> {
        i64::column_result(value).map(Seconds)
    }
}

impl ToSql for Seconds {
    fn to_sql(&self, a: Assign) -> Result<()> {
        a.assign_int(self.0)
    }
}

fn main() -> Result<()> {
    let c = Connection::open_in_memory()?;
    let s: Seconds = c.query_row("SELECT ?1 + 1", [Seconds(5)], |r| r.get(0))?;
    println!("{s:?}");
    Ok(())
}
