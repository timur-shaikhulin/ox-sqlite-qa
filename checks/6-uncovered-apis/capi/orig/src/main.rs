mod c_ext;
mod misc_capi;
mod session_rebaser;
mod session_strm;
mod util;

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--list") {
        for c in session_rebaser::CASES
            .iter()
            .chain(session_strm::CASES)
            .chain(misc_capi::CASES)
        {
            println!("{c}");
        }
        return;
    }

    let case = match args.get(1) {
        Some(c) => c.as_str(),
        None => {
            eprintln!("usage: capi-orig --list | capi-orig <CASE> <DIR>");
            std::process::exit(2);
        }
    };
    let dir = Path::new(args.get(2).map(|s| s.as_str()).unwrap_or("."));

    let out = session_rebaser::run(case, dir)
        .or_else(|| session_strm::run(case, dir))
        .or_else(|| misc_capi::run(case, dir));

    match out {
        Some(s) => print!("{s}"),
        None => {
            eprintln!("unknown case: {case}");
            std::process::exit(3);
        }
    }
}
