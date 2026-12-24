//! Files, locks, journals and descriptors through rusqlite's API. One case per
//! process: `files-probe CASE DIR` prints one line. The original opens its
//! files with the VFS named in QA_VFS (see part.sh), ox-rusqlite with its
//! default; where a case names a VFS, both engines get the same one.
//! Exit 3: a step that is not the one under test failed.
mod cases;
mod tools;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args[1] == "child" {
        println!("{}", tools::child_main(&args[2], &args[3], &args[4]));
        // (without closing anything: "crash" leaves the files as they are)
        std::process::exit(0);
    }
    if !std::path::Path::new(&args[2]).is_dir() {
        tools::broken("no directory");
    }
    match cases::run(&args[1], &args[2]) {
        Ok(s) => println!("{}", s.replace(['\t', '\n'], " ")),
        Err(e) => tools::broken(&tools::err(&e)),
    }
}
