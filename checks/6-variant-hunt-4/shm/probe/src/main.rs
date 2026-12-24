//! ox-rusqlite against rusqlite 0.44: one file used by several instances of
//! the library in one process, which share the locks and the WAL index. One
//! case per process: `shm-probe CASE DIR` prints one line. What depends on
//! timing is printed as "did it hold", never as a number.
//! Exit 3: a step that is not the one under test failed.
mod once;
mod threads;
mod times;
mod util;
mod wal;

use rusqlite::Result;
use std::path::Path;
use util::err;

fn run(case: &str, dir: &Path) -> Result<Option<String>> {
    let db = dir.join("a.db").to_string_lossy().into_owned();
    if case.starts_with("threads_") {
        return threads::case(case, &db);
    }
    if case.starts_with("time_") {
        return times::case(case, &db);
    }
    if let Some(s) = once::case(case, &db)? {
        return Ok(Some(s));
    }
    wal::case(case, &db)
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
