//! The configuration that SQLite 3.55.0 added.
use rusqlite::{config::DbConfig, Connection, Result};

fn main() -> Result<()> {
    let c = Connection::open_in_memory()?;
    println!("{:?}", c.db_config(DbConfig::SQLITE_DBCONFIG_VDBE_TRACE));
    Ok(())
}
