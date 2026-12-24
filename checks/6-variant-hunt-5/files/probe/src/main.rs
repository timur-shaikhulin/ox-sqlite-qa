//! Files, locks and logs with several processes, through rusqlite's API. One
//! case per run: `files5-probe CASE DIR` prints one line. The original opens
//! its files with the VFS named in QA_VFS (see part.sh), ox-rusqlite with its
//! default; where a case names a VFS, both engines get the same one.
//! Exit 3: a step that is not the one under test failed.
mod cases;
mod tools;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if !std::path::Path::new(&args[2]).is_dir() {
        tools::broken("no directory");
    }
    let run = || cases::run(&args[1], &args[2]);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
    // (a process a case forked comes here too, with its part of the case)
    let text = match r {
        Ok(Ok(s)) => s,
        Ok(Err(e)) if tools::is_forked() => tools::err(&e),
        Ok(Err(e)) => tools::broken(&tools::err(&e)),
        Err(_) if tools::is_forked() => "panic".to_string(),
        Err(_) => std::process::exit(101),
    };
    if tools::is_forked() {
        tools::end(&text);
    }
    println!("{}", text.replace(['\t', '\n'], " "));
}
