mod handles_paths;
mod zone_crash;

use rusqlite::{Connection, Error, Result, types::Value};
use std::{fs, path::Path, process::exit};

pub fn did<T>(r: Result<T>) -> String {
    r.map_or_else(why, |_| "ok".into())
}

pub fn why(e: Error) -> String {
    let code = e.sqlite_error().map_or(0, |e| e.extended_code);
    format!("error {code} ({e})")
}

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

pub fn io<T>(r: std::io::Result<T>) -> String {
    match r {
        Ok(_) => "ok".into(),
        Err(e) => format!("error {}", e.raw_os_error().unwrap_or(0)),
    }
}

pub fn list(dir: &Path) -> String {
    let entries = fs::read_dir(dir).unwrap();
    let mut names: Vec<_> = entries.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names.join(" ")
}

pub fn empty(dir: &Path) {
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
        ["serve", file] => handles_paths::serve(file),
        [case, dir, writer, reader] => {
            let dir = Path::new(dir);
            empty(dir);
            let known = handles_paths::run(case, dir, writer, reader)
                || zone_crash::run(case, dir, writer, reader);
            if !known {
                eprintln!("no case {case}");
                exit(2);
            }
            // Restore permissions in case readonly_attr set a file read-only
            let _ = clear_readonly_rec(dir);
            let _ = fs::remove_dir_all(dir);
        }
        _ => exit(2),
    }
}

fn clear_readonly_rec(dir: &Path) -> std::io::Result<()> {
    for e in fs::read_dir(dir)? {
        let p = e?.path();
        if let Ok(md) = fs::metadata(&p) {
            let mut perms = md.permissions();
            if perms.readonly() {
                perms.set_readonly(false);
                let _ = fs::set_permissions(&p, perms);
            }
            if md.is_dir() {
                let _ = clear_readonly_rec(&p);
            }
        }
    }
    Ok(())
}
