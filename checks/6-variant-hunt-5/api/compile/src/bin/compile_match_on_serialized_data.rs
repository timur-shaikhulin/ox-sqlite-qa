//! serialize::Data has two variants, and rusqlite lets a program say so.
use rusqlite::serialize::Data;
use rusqlite::{Connection, Result};

fn main() -> Result<()> {
    let mut c = Connection::open_in_memory()?;
    c.execute_batch("CREATE TABLE t(a)")?;
    let n = match c.serialize("main")? {
        Data::Owned(d) => d.len(),
        Data::Shared(d) => d.len(),
    };
    println!("{n}");
    Ok(())
}
