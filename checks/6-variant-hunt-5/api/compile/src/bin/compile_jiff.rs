//! With the feature jiff: a type of the program's own jiff 1.
use jiff::civil::Date;
use rusqlite::{Connection, Result};

fn main() -> Result<()> {
    let c = Connection::open_in_memory()?;
    let d = Date::new(2024, 2, 29).unwrap();
    let d: Date = c.query_row("SELECT ?1", [d], |r| r.get(0))?;
    println!("{d}");
    Ok(())
}
