//! One WAL file used by several `Library` values of ox-sqlite in one process,
//! against the original's C API, for what ox-rusqlite does not reach:
//! sqlite3_config, file controls, snapshots, the checkpoint that only asks.
//! usage: shm-api-probe <orig|ox> <case> <directory>
//!
//! The cases are written once. `open(lib, ..)` names the Library that opens
//! the connection; the original has one library, so there the number means
//! nothing. Prints one line, which part.sh compares.
mod orig;
mod ox;

pub const PERSIST_WAL: i32 = 10;
pub const DATA_VERSION: i32 = 35;
pub const EXTERNAL_READER: i32 = 40;
/// NOOP, PASSIVE, FULL, RESTART, TRUNCATE
const MODES: [i32; 5] = [-1, 0, 1, 2, 3];

/// A connection: the place in the engine's list.
pub type Con = usize;

pub trait Engine {
    /// sqlite3_config(SQLITE_CONFIG_SINGLETHREAD) in every library, before
    /// the first connection.
    fn single_thread(&mut self) -> i32;
    fn open(&mut self, lib: usize, path: &str) -> Con;
    fn close(&mut self, c: Con) -> i32;
    fn exec(&mut self, c: Con, sql: &str) -> i32;
    /// The first column of the first row, or "err N".
    fn get(&mut self, c: Con, sql: &str) -> String;
    /// A file control of "main" on a number: the result and the number after.
    fn control(&mut self, c: Con, op: i32, value: i32) -> (i32, i32);
    /// "log/copied", or "err N".
    fn checkpoint(&mut self, c: Con, mode: i32) -> String;
    /// Keeps a snapshot of `c`, which is in a read transaction.
    fn snapshot(&mut self, c: Con) -> i32;
    /// Opens the last snapshot kept of `c`.
    fn snapshot_open(&mut self, c: Con) -> i32;
    fn snapshot_recover(&mut self, c: Con) -> i32;
}

const COUNT: &str = "SELECT count(*) FROM t";
const INSERT: &str = "INSERT INTO t(x) VALUES('n')";
const CHECK: &str = "PRAGMA integrity_check";

fn len(path: &str) -> String {
    match std::fs::metadata(path) {
        Ok(m) => m.len().to_string(),
        Err(_) => "none".to_string(),
    }
}

/// A new WAL file with a table of one row, open in library 0.
fn create(e: &mut dyn Engine, db: &str) -> Con {
    let a = e.open(0, db);
    let r = e.exec(
        a,
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=OFF; \
         CREATE TABLE t(id INTEGER PRIMARY KEY, x); INSERT INTO t(x) VALUES('a')",
    );
    assert_eq!(r, 0, "the new file");
    a
}

fn all_modes(e: &mut dyn Engine, c: Con, log: &str) -> String {
    let mut out = Vec::new();
    for m in MODES {
        let r = e.checkpoint(c, m);
        out.push(format!("{m}={r} log={}", len(log)));
    }
    out.join(" ")
}

/// Two readers of one library and a writer of another. The second reader
/// needs no new lock on the file: the first has its read mark already.
fn second_reader(e: &mut dyn Engine, db: &str, lib: usize) -> String {
    let a = create(e, db);
    let b = e.open(lib, db);
    let c = e.open(lib, db);
    let mut out = vec![e.get(b, COUNT), e.get(c, COUNT)];
    e.exec(b, "BEGIN");
    out.push(e.get(b, COUNT));
    for _ in 0..3 {
        out.push(e.exec(a, INSERT).to_string());
        out.push(e.get(c, COUNT));
    }
    out.push(e.get(b, COUNT));
    e.exec(b, "COMMIT");
    out.push(e.get(b, COUNT));
    out.join(" ")
}

fn case(e: &mut dyn Engine, name: &str, db: &str) -> Option<String> {
    let log = format!("{db}-wal");
    Some(match name {
        "single_second_reader" => {
            let r = e.single_thread();
            format!("config={r} {}", second_reader(e, db, 1))
        }
        "control_single_one_library" => {
            let r = e.single_thread();
            format!("config={r} {}", second_reader(e, db, 0))
        }
        "control_serialized_second_reader" => second_reader(e, db, 1),
        "single_no_other_reader" => {
            let r = e.single_thread();
            let a = create(e, db);
            let b = e.open(1, db);
            let mut out = vec![format!("config={r}"), e.get(b, COUNT)];
            for _ in 0..4 {
                out.push(e.exec(a, INSERT).to_string());
                out.push(e.get(b, COUNT));
                out.push(e.exec(b, INSERT).to_string());
                out.push(e.get(a, COUNT));
            }
            out.join(" ")
        }
        // the second connection writes at once: no snapshot of its own is old
        "single_second_writer" => {
            let r = e.single_thread();
            let a = create(e, db);
            let b = e.open(1, db);
            let c = e.open(1, db);
            let mut out = vec![format!("config={r}"), e.get(c, COUNT)];
            e.exec(b, "BEGIN");
            out.push(e.get(b, COUNT));
            for _ in 0..3 {
                out.push(e.exec(a, INSERT).to_string());
                out.push(e.exec(c, INSERT).to_string());
                out.push(e.get(a, COUNT));
            }
            e.exec(b, "COMMIT");
            out.push(e.get(b, COUNT));
            out.push(e.get(a, CHECK));
            out.join(" ")
        }
        "single_checkpoints" => {
            let r = e.single_thread();
            let a = create(e, db);
            let b = e.open(1, db);
            let c = e.open(1, db);
            let mut out = vec![format!("config={r}")];
            for m in MODES {
                e.exec(b, "BEGIN");
                out.push(e.get(b, COUNT));
                out.push(e.exec(a, INSERT).to_string());
                out.push(e.checkpoint(c, m));
                e.exec(b, "COMMIT");
                out.push(e.checkpoint(c, m));
                out.push(e.get(c, COUNT));
            }
            out.join(" ")
        }
        // is there a reader in another process? (there is none)
        "external_reader" | "control_external_reader_one_library" => {
            let other = usize::from(name == "external_reader");
            let a = create(e, db);
            let b = e.open(other, db);
            let mut out = vec![format!("{:?}", e.control(a, EXTERNAL_READER, 7))];
            e.exec(b, "BEGIN");
            out.push(e.get(b, COUNT));
            out.push(format!("{:?}", e.control(a, EXTERNAL_READER, 7)));
            out.push(format!("{:?}", e.control(b, EXTERNAL_READER, 7)));
            e.exec(b, "COMMIT");
            out.push(format!("{:?}", e.control(a, EXTERNAL_READER, 7)));
            out.join(" ")
        }
        "data_version" => {
            let a = create(e, db);
            let b = e.open(1, db);
            let mut out = Vec::new();
            e.get(b, COUNT);
            let mut last = e.control(b, DATA_VERSION, 0);
            for (w, sql) in [
                (a, INSERT),
                (b, INSERT),
                (a, "PRAGMA user_version=3"),
                (a, COUNT),
            ] {
                if sql == COUNT {
                    e.get(w, sql);
                } else {
                    e.exec(w, sql);
                }
                e.get(b, COUNT);
                let now = e.control(b, DATA_VERSION, 0);
                out.push(format!("{} changed={}", now.0, now.1 != last.1));
                last = now;
            }
            out.join(" ")
        }
        "checkpoint_modes_idle" => {
            let a = create(e, db);
            let b = e.open(1, db);
            e.exec(a, INSERT);
            let one = all_modes(e, b, &log);
            e.exec(b, INSERT);
            format!("{one} {}", all_modes(e, a, &log))
        }
        "checkpoint_modes_with_old_reader" => {
            let a = create(e, db);
            let b = e.open(1, db);
            e.exec(b, "BEGIN");
            let old = e.get(b, COUNT);
            e.exec(a, INSERT);
            let one = all_modes(e, a, &log);
            let still = e.get(b, COUNT);
            e.exec(b, "COMMIT");
            format!(
                "{old} {one} {still} {} {}",
                e.get(b, COUNT),
                all_modes(e, a, &log)
            )
        }
        "checkpoint_modes_with_writer" => {
            let a = create(e, db);
            let b = e.open(1, db);
            e.exec(b, "BEGIN IMMEDIATE");
            e.exec(b, INSERT);
            let one = all_modes(e, a, &log);
            let r = e.exec(b, "COMMIT");
            format!("{one} {r} {}", all_modes(e, a, &log))
        }
        "persistent_log" => {
            let a = create(e, db);
            let b = e.open(1, db);
            let mut out = vec![format!("{:?}", e.control(b, PERSIST_WAL, 1))];
            out.push(e.exec(a, INSERT).to_string());
            out.push(e.close(a).to_string());
            out.push(e.close(b).to_string());
            out.push(format!("log={}", len(&log)));
            let c = e.open(2, db);
            let d = e.open(0, db);
            out.push(e.get(c, COUNT));
            out.push(e.exec(d, INSERT).to_string());
            out.push(e.get(c, COUNT));
            out.push(format!("{:?}", e.control(d, PERSIST_WAL, -1)));
            out.push(e.close(c).to_string());
            out.push(e.close(d).to_string());
            out.push(format!("log={}", len(&log)));
            out.join(" ")
        }
        // an old state is read again after another library has written
        "snapshot_open" => {
            let a = create(e, db);
            let b = e.open(1, db);
            let mut out = Vec::new();
            e.exec(b, "BEGIN");
            out.push(e.get(b, COUNT));
            out.push(e.snapshot(b).to_string());
            e.exec(b, "COMMIT");
            for _ in 0..3 {
                e.exec(a, INSERT);
            }
            out.push(e.get(b, COUNT));
            e.exec(b, "BEGIN");
            out.push(e.snapshot_open(b).to_string());
            out.push(e.get(b, COUNT));
            out.push(e.exec(b, INSERT).to_string());
            e.exec(b, "ROLLBACK");
            out.push(e.get(b, COUNT));
            out.join(" ")
        }
        // the state is gone: copied into the file, and then the log restarted
        "snapshot_after_checkpoint" => {
            let a = create(e, db);
            let b = e.open(1, db);
            let mut out = Vec::new();
            e.exec(b, "BEGIN");
            out.push(e.get(b, COUNT));
            out.push(e.snapshot(b).to_string());
            e.exec(b, "COMMIT");
            e.exec(a, INSERT);
            for mode in [0, 3] {
                out.push(e.checkpoint(a, mode));
                e.exec(b, "BEGIN");
                out.push(e.snapshot_open(b).to_string());
                out.push(e.get(b, COUNT));
                e.exec(b, "ROLLBACK");
                e.exec(a, INSERT);
            }
            out.push(e.get(b, COUNT));
            out.join(" ")
        }
        // a snapshot held open: a checkpoint of the other library stops at it
        "snapshot_held_and_checkpoint" => {
            let a = create(e, db);
            let b = e.open(1, db);
            let mut out = Vec::new();
            e.exec(b, "BEGIN");
            out.push(e.get(b, COUNT));
            out.push(e.snapshot(b).to_string());
            e.exec(b, "COMMIT");
            e.exec(a, INSERT);
            e.exec(b, "BEGIN");
            out.push(e.snapshot_open(b).to_string());
            out.push(e.get(b, COUNT));
            out.push(e.checkpoint(a, 0));
            out.push(e.exec(a, INSERT).to_string());
            out.push(e.get(b, COUNT));
            e.exec(b, "COMMIT");
            out.push(e.get(b, COUNT));
            out.push(e.snapshot_recover(a).to_string());
            out.push(e.checkpoint(b, 3));
            out.push(e.get(a, CHECK));
            out.join(" ")
        }
        // eight libraries in turn: each sees all the others' rows
        "eight_libraries" => {
            let mut all = vec![create(e, db)];
            for lib in 1..8 {
                all.push(e.open(lib, db));
            }
            let mut wrong = 0;
            for i in 0..80usize {
                if e.exec(all[i % 8], INSERT) != 0 {
                    wrong += 1;
                }
                for &c in &all {
                    if e.get(c, COUNT) != (i + 2).to_string() {
                        wrong += 1;
                    }
                }
                if i % 11 == 10 {
                    e.checkpoint(all[(i * 3) % 8], (i % 4) as i32);
                }
            }
            for c in all.drain(1..) {
                wrong += e.close(c);
            }
            format!("wrong={wrong} {} {}", e.get(0, COUNT), e.get(0, CHECK))
        }
        // five readers of different states: every read mark is in use
        "all_read_marks" => {
            let a = create(e, db);
            let mut readers = Vec::new();
            for lib in 1..8 {
                let c = e.open(lib, db);
                e.exec(c, "BEGIN");
                e.get(c, COUNT);
                readers.push(c);
                e.exec(a, INSERT);
            }
            let mut out: Vec<String> = Vec::new();
            for &c in &readers {
                out.push(e.get(c, COUNT));
            }
            out.push(e.checkpoint(a, 0));
            for &c in &readers {
                e.exec(c, "COMMIT");
                out.push(e.checkpoint(a, 0));
                out.push(e.get(c, COUNT));
            }
            out.push(e.checkpoint(a, 3));
            out.push(format!("log={}", len(&log)));
            out.join(" ")
        }
        _ => return None,
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let db = format!("{}/a.db", args[3]);
    let mut engine: Box<dyn Engine> = match args[1].as_str() {
        "orig" => Box::new(orig::Orig::new()),
        _ => Box::new(ox::Ox::new()),
    };
    match case(engine.as_mut(), &args[2], &db) {
        Some(s) => println!("{}", s.replace(['\t', '\n'], " ")),
        None => {
            println!("unknown case {}", args[2]);
            std::process::exit(3);
        }
    }
}
