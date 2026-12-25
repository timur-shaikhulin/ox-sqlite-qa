mod conversions;
mod functions;
mod metadata;
mod speed;
mod util;

use rusqlite::{version, version_number, Result};
use std::path::Path;
use util::*;

fn run(case: &str, dir: &Path) -> Result<Option<String>> {
    if case == "control_version" {
        return Ok(Some(format!("{} {}", version(), version_number())));
    }
    if let Some(s) = functions::run(case, dir)? {
        return Ok(Some(s));
    }
    if let Some(s) = conversions::run(case, dir)? {
        return Ok(Some(s));
    }
    if let Some(s) = metadata::run(case, dir)? {
        return Ok(Some(s));
    }
    if let Some(s) = speed::run(case, dir)? {
        return Ok(Some(s));
    }
    Ok(None)
}

fn main() {
    main_with(run);
}
