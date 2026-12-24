//! What every program does.
use rusqlite::{params, Connection, OptionalExtension, Result};

fn main() -> Result<()> {
    let c = Connection::open_in_memory()?;
    c.execute("CREATE TABLE t(a, b)", [])?;
    c.execute("INSERT INTO t VALUES(?1, ?2)", params![1, "x"])?;
    let r: Option<(i64, String)> = c
        .query_row("SELECT a, b FROM t", (), |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    println!("{r:?}");
    Ok(())
}
