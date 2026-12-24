//! ffi::Error::extended_code is a NonZeroI32.
use rusqlite::{Connection, Error, Result};

fn main() -> Result<()> {
    let c = Connection::open_in_memory()?;
    c.execute_batch("CREATE TABLE t(a UNIQUE); INSERT INTO t VALUES(1)")?;
    if let Err(Error::SqliteFailure(e, _)) = c.execute("INSERT INTO t VALUES(1)", []) {
        println!("{}", e.extended_code.get());
    }
    Ok(())
}
