mod byte_locks;
mod folder_locks;
mod util;

use std::env;
use std::path::Path;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.get(1).map(String::as_str) == Some("child") {
        let role = &args[2];
        let rest = &args[3..];
        if byte_locks::run_child(role, rest).is_some() {
            return;
        }
        if folder_locks::run_child(role, rest).is_some() {
            return;
        }
        eprintln!("unknown child role {role}");
        std::process::exit(3);
    }

    let case = &args[1];
    let dir = Path::new(&args[2]);
    let res = if case.starts_with("brl_") {
        byte_locks::run(case, dir)
    } else if case.starts_with("fld_") {
        folder_locks::run(case, dir)
    } else {
        Ok(None)
    };
    match res {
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
