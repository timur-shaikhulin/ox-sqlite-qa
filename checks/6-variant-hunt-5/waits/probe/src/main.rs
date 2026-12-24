//! How ox-rusqlite waits for locks and runs statements, against rusqlite.
//! One case per process: `waits-probe CASE DIR` prints one line. Values that
//! depend on timing are printed as "is it within the limit"; the numbers go
//! to stderr.
//! Exit 3: a step that is not the one under test failed.
mod keeps;
mod mid;
mod ops;
#[cfg(feature = "with_session")]
mod sess;
mod threads;
mod times;
#[cfg(feature = "with_unlock_notify")]
mod unlock;
mod util;

use rusqlite::Result;
use util::err;

fn run(case: &str, dir: &str) -> Result<Option<String>> {
    if let Some(s) = keeps::case(case, dir)? {
        return Ok(Some(s));
    }
    if let Some(s) = ops::case(case, dir)? {
        return Ok(Some(s));
    }
    if let Some(s) = mid::case(case, dir)? {
        return Ok(Some(s));
    }
    if let Some(s) = threads::case(case, dir)? {
        return Ok(Some(s));
    }
    #[cfg(feature = "with_session")]
    if let Some(s) = sess::case(case, dir)? {
        return Ok(Some(s));
    }
    #[cfg(feature = "with_unlock_notify")]
    if let Some(s) = unlock::case(case)? {
        return Ok(Some(s));
    }
    times::case(case, dir)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match run(&args[1], &args[2]) {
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
