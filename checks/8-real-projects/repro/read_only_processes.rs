// Four processes read a file that nobody writes to, each through connections
// opened read-only, as imessage-exporter's tests do: every 2 ms each of them
// opens the file, reads and closes it, all at the same moment.
// (COUNTS=FILE gets the numbers of one run.)
use rusqlite::{Connection, OpenFlags};
use std::collections::BTreeSet;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn read_only() -> rusqlite::Result<i64> {
    let db = Connection::open_with_flags("app.db", OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.query_row("SELECT count(*) FROM t", [], |r| r.get(0))
}
fn now() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap()
}

fn main() {
    if let Some(begin) = std::env::args().nth(1) {
        let begin = Duration::from_millis(begin.parse().unwrap());
        for i in 0..10_000 {
            while now() < begin + Duration::from_millis(2) * i {
                std::hint::spin_loop();
            }
            if let Err(e) = read_only() {
                println!("{e}");
            }
        }
        return;
    }
    let db = Connection::open("app.db").unwrap();
    db.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES (1),(2),(3)").unwrap();
    drop(db);

    let begin = (now() + Duration::from_millis(300)).as_millis().to_string();
    let me = std::env::current_exe().unwrap();
    let readers: Vec<_> = (0..4).map(|_| Command::new(&me).arg(&begin).stdout(Stdio::piped()).spawn().unwrap()).collect();
    let mut failed = vec![];
    for c in readers {
        let out = String::from_utf8(c.wait_with_output().unwrap().stdout).unwrap();
        failed.extend(out.lines().map(str::to_owned));
    }
    if let Some(f) = std::env::var_os("COUNTS") {
        writeln!(std::fs::OpenOptions::new().create(true).append(true).open(f).unwrap(), "{} of 40000 reads failed", failed.len()).unwrap();
    }
    println!("4 processes, 10000 reads each; errors: {:?}", failed.into_iter().collect::<BTreeSet<_>>());
}
