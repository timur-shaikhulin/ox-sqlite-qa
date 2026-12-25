//! A process that is killed while it writes; then another one opens the files.
use crate::{empty, list, processes::Other};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    thread::sleep,
    time::{Duration, Instant},
};

pub fn run(case: &str, dir: &Path, writer: &str, reader: &str) -> bool {
    match case {
        "kill_delete" => big(dir, "DELETE", writer, reader),
        "kill_wal" => big(dir, "WAL", writer, reader),
        "attached_during" => attached(dir, true, writer, reader),
        "attached_after" => attached(dir, false, writer, reader),
        _ => return false,
    }
    true
}

/// Killed in the middle of a transaction that is larger than its cache: nothing of it may stay
fn big(dir: &Path, mode: &str, writer: &str, reader: &str) {
    let file = dir.join("a.db");
    let mut seen = BTreeMap::<String, u32>::new();
    for ms in [0, 5, 20, 60, 150] {
        empty(dir);
        let mut w = Other::start(writer, &file);
        assert_eq!(w.ask(&format!("PRAGMA journal_mode={mode}")), mode.to_lowercase());
        w.must("CREATE TABLE t(i INTEGER PRIMARY KEY, v INT, b)");
        w.must("CREATE INDEX x ON t(v)");
        w.must("WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<5000) INSERT INTO t SELECT i, i, zeroblob(1000) FROM n");
        w.must("PRAGMA cache_size=20");
        w.must("BEGIN");
        w.must("UPDATE t SET v = -v WHERE i <= 2500");
        w.tell("UPDATE t SET v = v + 7, b = randomblob(1200)");
        sleep(Duration::from_millis(ms));
        w.kill();
        let mut lines = vec![format!("left by the kill: {}", list(dir))];
        for exe in [reader, writer] {
            let mut o = Other::start(exe, &file);
            o.ask("timeout 5000");
            let what = if exe == reader && lines.len() == 1 { "opened after it" } else { "then by the writer" };
            lines.push(format!("{what}: {}, {}", o.ask("SELECT count(*), sum(v), sum(length(b)) FROM t"), o.ask("PRAGMA integrity_check")));
            lines.push(format!("  writes: {}", o.ask("UPDATE t SET v = v + 1 WHERE i = 1")));
            o.end();
        }
        *seen.entry(lines.join("\n")).or_default() += 1;
    }
    for (lines, n) in seen {
        println!("{n} of 5 times:\n{lines}");
    }
}

const FILES: [&str; 5] = ["a", "b", "c", "d", "e"];

fn has(dir: &Path, part: &str) -> bool {
    list(dir).contains(part)
}

/// v of all five files, each read on its own
fn state(exe: &str, dir: &Path) -> String {
    let read = |name: &str| {
        let mut o = Other::start(exe, &dir.join(format!("{name}.db")));
        o.ask("timeout 5000");
        let v = o.ask("SELECT group_concat(DISTINCT v) FROM t");
        let ok = o.ask("PRAGMA integrity_check");
        o.end();
        if ok == "ok" || v == ok { v } else { format!("{v} and integrity_check {ok}") }
    };
    FILES.map(read).join(", ")
}

/// How many journals name the super-journal: they do so at their end
fn named(dir: &Path) -> u64 {
    let mut n = 0;
    for name in FILES {
        let Ok(mut file) = File::open(dir.join(format!("{name}.db-journal"))) else { continue };
        let size = file.metadata().unwrap().len();
        file.seek(SeekFrom::Start(size.saturating_sub(1000))).unwrap();
        let mut end = Vec::new();
        let _ = file.read_to_end(&mut end); // (it may be locked while it is written)
        n += u64::from(end.windows(3).any(|w| w == b"-mj"));
    }
    n
}

/// #180: five attached files change in one transaction. One journal after the other gets the
/// super-journal's name. The process is killed while the super-journal exists, at 1 to 5 names (then
/// all files must be old: v = 0), or when it has just been deleted (all new: v = 1).
fn attached(dir: &Path, during: bool, writer: &str, reader: &str) {
    const ROUNDS: u64 = 15;
    let right = if during { "0, 0, 0, 0, 0" } else { "1, 1, 1, 1, 1" };
    let (mut round, mut tries, mut bad) = (0, 0, BTreeMap::<String, u32>::new());
    let mut names = BTreeMap::<u64, u32>::new();
    while round < ROUNDS {
        tries += 1;
        assert!(tries < 60, "the kill does not come at the right time");
        empty(dir);
        let mut w = Other::start(writer, &dir.join("a.db"));
        for name in &FILES[1..] {
            w.must(&format!("ATTACH '{}' AS {name}", dir.join(format!("{name}.db")).display()));
        }
        for db in ["main", "b", "c", "d", "e"] {
            w.must(&format!("CREATE TABLE {db}.t(i INTEGER PRIMARY KEY, v, b)"));
            w.must(&format!("WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<1500) INSERT INTO {db}.t SELECT i, 0, zeroblob(1500) FROM n"));
        }
        w.must("BEGIN");
        for db in ["main", "b", "c", "d", "e"] {
            w.must(&format!("UPDATE {db}.t SET v = 1"));
        }
        w.tell("COMMIT");
        let start = Instant::now();
        while !has(dir, "-mj") && start.elapsed().as_secs() < 10 {}
        // three rounds for each number of names; now and then a moment later
        let least = if during { round % 5 + 1 } else { 0 };
        while has(dir, "-mj") && (!during || named(dir) < least) {}
        if during {
            sleep(Duration::from_millis(tries % 3 * 5));
        }
        w.kill();
        sleep(Duration::from_millis(50));
        // (only a kill that came at the right time counts)
        let (left, n) = (list(dir), named(dir));
        if left.contains("-mj") != during || !left.contains("-journal") || n < least {
            eprintln!("missed, wanted {least} names: {left}");
            continue;
        }
        round += 1;
        *names.entry(n).or_default() += 1;
        let first = state(reader, dir);
        if first != right {
            let then = state(writer, dir);
            let again = state(reader, dir);
            eprintln!("left: {left}, {n} with the name; read first: {first}; by the writer: {then}; again: {again}");
            // which files are not right varies, so only what is wrong with them is said
            let mut what: Vec<&str> = first.split(", ").filter(|v| !right.contains(v)).collect();
            what.sort();
            what.dedup();
            // (a file that cannot be read yet is one thing, a wrong state another)
            let word = if what.iter().all(|v| v.starts_with("error ")) { "refused" } else { "WRONG" };
            let healed = if then == right && again == right { "right" } else { "WRONG" };
            *bad.entry(format!("{word} in some files: {}; after the writer has opened them: {healed}", what.join(" and "))).or_default() += 1;
        }
    }
    for (n, times) in names {
        eprintln!("{times} of {ROUNDS} kills: {n} of 5 journals name the super-journal");
    }
    if bad.is_empty() {
        println!("all {ROUNDS} times the first reader sees one state in all files: {right}");
    }
    for (what, n) in bad {
        eprintln!("{n} of {ROUNDS}: {what}");
        println!("{what}");
    }
}
