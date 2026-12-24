//! `?` turns a serde_json::Error into rusqlite's Error.
fn parse(s: &str) -> rusqlite::Result<serde_json::Value> {
    Ok(serde_json::from_str(s)?)
}

fn main() {
    println!("{}", parse("{").unwrap_err());
}
