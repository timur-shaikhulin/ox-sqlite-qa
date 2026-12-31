//! probe CASE DIR WRITER READER
//!
//! One program, built once with rusqlite over SQLite's C and once with ox-rusqlite. It prints what
//! the engine did, the same lines at every run; what varies goes to stderr. DIR is emptied first.
//! WRITER and READER are this program, built with one or the other engine: a case that needs other
//! processes starts them (`probe serve FILE`). A line with the word WRONG is never right.
mod crash;
mod files;
mod memory;
mod processes;

use rusqlite::{Connection, Error, Result, types::Value};
use std::{fs, path::Path, process::exit};

/// "ok", or the error with its extended code
pub fn did<T>(r: Result<T>) -> String {
    r.map_or_else(why, |_| "ok".into())
}

pub fn why(e: Error) -> String {
    let code = e.sqlite_error().map_or(0, |e| e.extended_code.get());
    format!("error {code} ({e})")
}

/// Runs one statement: its rows as "a|b, a|b", "ok" if it has no columns, or the error
pub fn sql(c: &Connection, text: &str) -> String {
    try_sql(c, text).unwrap_or_else(why)
}

fn try_sql(c: &Connection, text: &str) -> Result<String> {
    let mut statement = c.prepare(text)?;
    let columns = statement.column_count();
    if columns == 0 {
        statement.execute([])?;
        return Ok("ok".into());
    }
    let mut rows = statement.query([])?;
    let mut all = Vec::new();
    while let Some(row) = rows.next()? {
        let mut line = Vec::new();
        for i in 0..columns {
            line.push(match row.get(i)? {
                Value::Null => "NULL".into(),
                Value::Integer(n) => n.to_string(),
                Value::Real(x) => format!("{x:?}"),
                Value::Text(t) => t,
                Value::Blob(b) => format!("{} bytes", b.len()),
            });
        }
        all.push(line.join("|"));
    }
    Ok(all.join(", "))
}

/// What Windows said to a file operation
pub fn io<T>(r: std::io::Result<T>) -> String {
    match r {
        Ok(_) => "ok".into(),
        Err(e) => format!("error {}", e.raw_os_error().unwrap_or(0)),
    }
}

/// The names of the files in a folder
pub fn list(dir: &Path) -> String {
    let entries = fs::read_dir(dir).unwrap();
    let mut names: Vec<_> = entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names.join(" ")
}

pub fn empty(dir: &Path) {
    // (Windows may need a moment after a process was killed)
    for _ in 0..100 {
        if fs::remove_dir_all(dir).is_ok() || !dir.exists() {
            return fs::create_dir_all(dir).unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("cannot empty the folder");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["version"] => {
            let c = Connection::open_in_memory().unwrap();
            println!("{}", sql(&c, "SELECT sqlite_version()"));
            eprintln!("{}", sql(&c, "SELECT sqlite_source_id()"));
        }
        ["serve", file] => processes::serve(file),
        [case, dir, writer, reader] => {
            let dir = Path::new(dir);
            empty(dir);
            let known = files::run(case, dir, writer, reader)
                || memory::run(case, dir, writer)
                || crash::run(case, dir, writer, reader)
                || processes::run(case, dir, writer, reader);
            if !known {
                eprintln!("no case {case}");
                exit(2);
            }
            let _ = fs::remove_dir_all(dir);
        }
        _ => exit(2),
    }
}
