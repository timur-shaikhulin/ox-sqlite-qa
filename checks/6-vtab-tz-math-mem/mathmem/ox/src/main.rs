#![forbid(unsafe_code)]
mod cases;
mod util;

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--list") {
        for c in cases::CASES {
            println!("{c}");
        }
        return;
    }

    let case = match args.get(1) {
        Some(c) => c.as_str(),
        None => {
            eprintln!("usage: mathmem-ox --list | mathmem-ox <CASE> <DIR>");
            std::process::exit(2);
        }
    };
    let dir = Path::new(args.get(2).map(|s| s.as_str()).unwrap_or("."));
    match cases::run(case, dir) {
        Some(s) => print!("{s}"),
        None => {
            eprintln!("unknown case: {case}");
            std::process::exit(3);
        }
    }
}
