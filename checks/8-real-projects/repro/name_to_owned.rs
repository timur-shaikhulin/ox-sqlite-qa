// What asynchronous wrappers of rusqlite do with a name: keep a copy of it
// and open the connection in a thread of its own.
use rusqlite::{Connection, Name, OpenFlags, Result};

fn open_in_thread(vfs: impl Name) -> Result<Connection> {
    let vfs = vfs.as_cstr()?.to_owned();
    std::thread::spawn(move || {
        Connection::open_in_memory_with_flags_and_vfs(OpenFlags::default(), vfs.as_c_str())
    })
    .join()
    .unwrap()
}

fn main() -> Result<()> {
    let db = open_in_thread("unix")?;
    let n: i64 = db.query_row("SELECT 40 + 2", [], |r| r.get(0))?;
    println!("{n}");
    Ok(())
}
