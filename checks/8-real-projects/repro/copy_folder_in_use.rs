// A program copies the files of the folder in which it has a database open, as
// reedline's and agent-of-empires' tests do, and looks at each file as tgrep does.
use rusqlite::Connection;
use std::{fs, io, path::Path};

fn copy_all(from: &Path, to: &Path, depth: usize) -> io::Result<usize> {
    fs::create_dir(to)?;
    let mut n = 0;
    for e in fs::read_dir(from)? {
        let (from, to) = (e.as_ref().unwrap().path(), to.join(e.unwrap().file_name()));
        // (metadata follows links, as cp -rL, tar -h or Python's shutil.copytree do)
        n += if fs::metadata(&from)?.is_dir() {
            if depth == 5 { return Err(io::Error::other("a folder in a folder in a folder ...")); }
            copy_all(&from, &to, depth + 1)?
        } else {
            fs::copy(&from, &to)?;
            1
        };
    }
    Ok(n)
}

fn main() {
    for mode in ["delete", "wal"] {
        fs::create_dir(mode).unwrap();
        let db = Connection::open(format!("{mode}/app.db")).unwrap();
        db.pragma_update(None, "journal_mode", mode).unwrap();
        db.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES (1)").unwrap();

        println!("journal_mode={mode}, the database is open, no transaction:");
        let mut names: Vec<_> = fs::read_dir(mode).unwrap().map(|e| e.unwrap().path()).collect();
        names.sort();
        for p in names {
            let regular = fs::symlink_metadata(&p).unwrap().is_file();
            let copied = fs::copy(&p, "copy").map(|_| "copied".to_owned()).unwrap_or_else(|e| e.to_string());
            println!("  {}: regular file: {regular}, fs::copy: {copied}", p.display());
        }
        let all = copy_all(Path::new(mode), Path::new(&format!("{mode}-copy")), 0);
        println!("  the folder with all in it: {}", all.map(|_| "copied".to_owned()).unwrap_or_else(|e| e.to_string()));
        drop(db);
    }
}
