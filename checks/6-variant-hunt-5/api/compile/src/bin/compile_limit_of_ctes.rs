//! The limit that SQLite 3.55.0 added.
use rusqlite::{limits::Limit, Connection, Result};

fn main() -> Result<()> {
    let c = Connection::open_in_memory()?;
    println!("{}", c.limit(Limit::SQLITE_LIMIT_CTES)?);
    c.set_limit(Limit::SQLITE_LIMIT_CTES, 1)?;
    println!("{}", c.limit(Limit::SQLITE_LIMIT_CTES)?);
    Ok(())
}
