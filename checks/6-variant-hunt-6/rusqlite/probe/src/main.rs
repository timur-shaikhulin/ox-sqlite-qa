mod backup;
mod preupdate_and_dml;
mod util;

use rusqlite::Result;
use std::path::Path;

fn run_all(case: &str, dir: &Path) -> Result<Option<String>> {
    if let Some(s) = backup::run(case, dir)? {
        return Ok(Some(s));
    }
    preupdate_and_dml::run(case, dir)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--list") {
        for c in backup::CASES.iter().chain(preupdate_and_dml::CASES) {
            println!("{c}");
        }
        return;
    }
    util::main_with(run_all);
}
