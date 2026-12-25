mod area_a;
mod area_b;
mod area_c;
mod area_d;
mod c_ext;
mod util;

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--list") {
        for c in area_a::CASES
            .iter()
            .chain(area_b::CASES)
            .chain(area_c::CASES)
            .chain(area_d::CASES)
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

    let out = area_a::run(case, dir)
        .or_else(|| area_b::run(case, dir))
        .or_else(|| area_c::run(case, dir))
        .or_else(|| area_d::run(case, dir));

    match out {
        Some(s) => print!("{s}"),
        None => {
            eprintln!("unknown case: {case}");
            std::process::exit(3);
        }
    }
}
