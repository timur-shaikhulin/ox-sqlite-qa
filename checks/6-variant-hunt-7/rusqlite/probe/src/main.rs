mod arrays_fn_text;
mod util;
mod v0231_conns;
mod vtab_stack;
mod win_agg;

use rusqlite::Result;
use std::path::Path;

fn run_all(case: &str, dir: &Path) -> Result<Option<String>> {
    if let Some(s) = win_agg::run(case, dir)? {
        return Ok(Some(s));
    }
    if let Some(s) = arrays_fn_text::run(case, dir)? {
        return Ok(Some(s));
    }
    if let Some(s) = vtab_stack::run(case, dir)? {
        return Ok(Some(s));
    }
    v0231_conns::run(case, dir)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--list") {
        for c in win_agg::CASES
            .iter()
            .chain(arrays_fn_text::CASES)
            .chain(vtab_stack::CASES)
            .chain(v0231_conns::CASES)
        {
            println!("{c}");
        }
        return;
    }
    util::main_with(run_all);
}
