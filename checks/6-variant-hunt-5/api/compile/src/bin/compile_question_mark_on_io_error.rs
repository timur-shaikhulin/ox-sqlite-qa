//! `?` turns an std::io::Error into rusqlite's Error.
fn length(path: &str) -> rusqlite::Result<usize> {
    Ok(std::fs::read(path)?.len())
}

fn main() {
    let e = length("/nonexistent/file").unwrap_err();
    println!("{}", matches!(e, rusqlite::Error::SqliteFailure(..)));
    println!("{:?}", e.sqlite_error_code());
}
