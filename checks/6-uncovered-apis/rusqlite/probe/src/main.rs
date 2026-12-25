mod more_rusqlite;
mod pragmas_and_sql;
mod session_strm;
mod tx_config_wal_ser_blob;
mod util;

use rusqlite::Result;
use std::path::Path;

fn run_all(case: &str, dir: &Path) -> Result<Option<String>> {
    if let Some(s) = session_strm::run(case, dir)? {
        return Ok(Some(s));
    }
    if let Some(s) = pragmas_and_sql::run(case, dir)? {
        return Ok(Some(s));
    }
    if let Some(s) = tx_config_wal_ser_blob::run(case, dir)? {
        return Ok(Some(s));
    }
    more_rusqlite::run(case, dir)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--list") {
        for c in session_strm::CASES
            .iter()
            .chain(pragmas_and_sql::CASES)
            .chain(tx_config_wal_ser_blob::CASES)
            .chain(more_rusqlite::CASES)
        {
            println!("{c}");
        }
        return;
    }
    util::main_with(run_all);
}
