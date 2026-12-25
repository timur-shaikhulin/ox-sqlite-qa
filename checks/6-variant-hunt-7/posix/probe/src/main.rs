mod posix_cases;
mod util;

use std::env;
use std::path::Path;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.get(1).map(String::as_str) == Some("--list") {
        for c in posix_cases::CASES {
            println!("{c}");
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("child") {
        let role = &args[2];
        let rest: Vec<&str> = args[3..].iter().map(String::as_str).collect();
        if posix_cases::run_child(role, &rest).is_some() {
            return;
        }
        eprintln!("unknown child role {role}");
        std::process::exit(3);
    }

    let case = &args[1];
    let dir = Path::new(&args[2]);
    match posix_cases::run(case, dir) {
        Ok(Some(s)) => println!("{}", s.replace(['\t', '\n'], " ")),
        Ok(None) => {
            println!("unknown case {case}");
            std::process::exit(3);
        }
        Err(e) => {
            println!("setup {}", util::err_code(&e).replace(['\t', '\n'], " "));
            std::process::exit(3);
        }
    }
}
