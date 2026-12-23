//! ox-rusqlite against rusqlite 0.44: waiting for locks, interrupts, hooks,
//! blobs, backups, the statement cache, transactions, threads. One case per
//! process: `rusqlite-probe CASE DIR` prints one line. Values that depend on
//! timing (how often something ran while waiting) are printed as "is it what
//! one run gives", never as a count.
//! Exit 3: a step that is not the one under test failed.
mod locks;
mod many;
mod objects;
mod util;

use rusqlite::{Connection, Result};
use std::path::Path;
use util::err;

fn run(case: &str, dir: &Path) -> Result<Option<String>> {
    let db = dir.join("a.db").to_string_lossy().into_owned();
    if case == "version" {
        let c = Connection::open_in_memory()?;
        return c
            .query_row("SELECT sqlite_version()", [], |r| r.get(0))
            .map(Some);
    }
    if let Some(name) = case.strip_prefix("handler_") {
        return locks::handler_case(name, &db);
    }
    if let Some(s) = locks::case(case, &db)? {
        return Ok(Some(s));
    }
    if let Some(s) = objects::case(case, &db)? {
        return Ok(Some(s));
    }
    many::case(case, &db)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match run(&args[1], Path::new(&args[2])) {
        Ok(Some(s)) => println!("{}", s.replace(['\t', '\n'], " ")),
        Ok(None) => {
            println!("unknown case {}", args[1]);
            std::process::exit(3);
        }
        Err(e) => {
            println!("setup {}", err(&e).replace(['\t', '\n'], " "));
            std::process::exit(3);
        }
    }
}
