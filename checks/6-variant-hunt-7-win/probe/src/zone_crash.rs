use crate::{empty, handles_paths::Other, list, sql};
use rusqlite::Connection;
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
        _ if case.starts_with("zone_") => zone(),
        "attached_during" => attached(dir, true, writer, reader, "five"),
        "attached_after" => attached(dir, false, writer, reader, "five"),
        "attached_diff_dirs" => attached(dir, true, writer, reader, "diff_dirs"),
        "attached_relative" => attached(dir, true, writer, reader, "relative"),
        "attached_unicode" => attached(dir, true, writer, reader, "unicode"),
        _ => return false,
    }
    true
}

fn zone() {
    let c = Connection::open_in_memory().unwrap();
    let times = [
        // 1970 & pre-1970 negative epochs
        "1960-01-15 12:00:00",
        "1969-07-15 12:00:00",
        "1970-01-01 00:00:00",
        // Leap years & 2038
        "2000-02-29 12:00:00",
        "2024-02-29 12:00:00",
        "2038-01-20 00:00:00",
        // 2026 winter / summer / DST boundaries (US, EU, Lord Howe, Tuesday/Thursday)
        "2026-01-15 00:00:00",
        "2026-03-08 06:59:00",
        "2026-03-08 07:00:00",
        "2026-03-08 07:30:00",
        "2026-03-10 06:59:00",
        "2026-03-10 07:00:00",
        "2026-03-29 00:59:00",
        "2026-03-29 01:00:00",
        "2026-04-04 14:59:00",
        "2026-04-04 15:00:00",
        "2026-07-15 00:00:00",
        "2026-10-03 15:29:00",
        "2026-10-03 15:30:00",
        "2026-10-25 00:59:00",
        "2026-10-25 01:00:00",
        "2026-11-01 05:59:00",
        "2026-11-01 06:00:00",
        "2026-11-01 06:30:00",
        "2026-11-05 05:59:00",
        "2026-11-05 06:00:00",
    ];
    for t in times {
        let loc = sql(&c, &format!("SELECT datetime('{t}', 'localtime')"));
        let utc = sql(&c, &format!("SELECT datetime('{t}', 'utc')"));
        println!("{t}: loc={loc} | utc={utc}");
    }
}

fn has_mj(dir: &Path) -> bool {
    list(dir).contains("-mj")
}

fn named_mj(files: &[std::path::PathBuf]) -> u64 {
    let mut n = 0;
    for db_p in files {
        let j = Path::new(&format!("{}-journal", db_p.display())).to_path_buf();
        let Ok(mut file) = File::open(j) else { continue };
        let size = file.metadata().unwrap().len();
        file.seek(SeekFrom::Start(size.saturating_sub(1000))).unwrap();
        let mut end = Vec::new();
        let _ = file.read_to_end(&mut end);
        n += u64::from(end.windows(3).any(|w| w == b"-mj"));
    }
    n
}

fn state(exe: &str, files: &[std::path::PathBuf]) -> String {
    let mut out = Vec::new();
    for f in files {
        let mut o = Other::start(exe, f);
        o.ask("timeout 5000");
        let v = o.ask("SELECT group_concat(DISTINCT v) FROM t");
        let ok = o.ask("PRAGMA integrity_check");
        o.end();
        out.push(if ok == "ok" || v == ok { v } else { format!("{v} and integrity_check {ok}") });
    }
    out.join(", ")
}

fn attached(dir: &Path, during: bool, writer: &str, reader: &str, layout: &str) {
    const ROUNDS: u64 = 10;
    let (mut round, mut tries, mut bad) = (0, 0, BTreeMap::<String, u32>::new());
    while round < ROUNDS {
        tries += 1;
        assert!(tries < 60, "the kill does not come at the right time ({layout})");
        empty(dir);
        let (main_dir, db_files, attach_specs): (std::path::PathBuf, Vec<std::path::PathBuf>, Vec<(String, String)>) =
            match layout {
                "five" => {
                    let fs = ["a", "b", "c", "d", "e"]
                        .into_iter()
                        .map(|n| dir.join(format!("{n}.db")))
                        .collect::<Vec<_>>();
                    let att = ["b", "c", "d", "e"]
                        .into_iter()
                        .map(|n| (n.to_owned(), dir.join(format!("{n}.db")).display().to_string()))
                        .collect();
                    (dir.to_path_buf(), fs, att)
                }
                "diff_dirs" => {
                    let d1 = dir.join("d1");
                    let d2 = dir.join("d2");
                    std::fs::create_dir_all(&d1).unwrap();
                    std::fs::create_dir_all(&d2).unwrap();
                    let f1 = d1.join("a.db");
                    let f2 = d2.join("b.db");
                    let att = vec![("b".into(), f2.display().to_string())];
                    (d1, vec![f1, f2], att)
                }
                "relative" => {
                    std::env::set_current_dir(dir).unwrap();
                    let f1 = dir.join("a.db");
                    let f2 = dir.join("b.db");
                    (dir.to_path_buf(), vec![f1, f2], vec![("b".into(), "b.db".into())])
                }
                "unicode" => {
                    let ud = dir.join("日本語");
                    std::fs::create_dir_all(&ud).unwrap();
                    let f1 = ud.join("a.db");
                    let f2 = ud.join("b.db");
                    let att = vec![("b".into(), f2.display().to_string())];
                    (ud, vec![f1, f2], att)
                }
                _ => unreachable!(),
            };
        let mut w = Other::start(writer, &db_files[0]);
        for (alias, spec) in &attach_specs {
            w.must(&format!("ATTACH '{spec}' AS {alias}"));
        }
        let mut aliases = vec!["main".to_owned()];
        for (alias, _) in &attach_specs {
            aliases.push(alias.clone());
        }
        for db in &aliases {
            w.must(&format!("CREATE TABLE {db}.t(i INTEGER PRIMARY KEY, v, b)"));
            w.must(&format!("WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<1500) INSERT INTO {db}.t SELECT i, 0, zeroblob(1500) FROM n"));
        }
        w.must("BEGIN");
        for db in &aliases {
            w.must(&format!("UPDATE {db}.t SET v = 1"));
        }
        w.tell("COMMIT");
        let start = Instant::now();
        while !has_mj(&main_dir) && start.elapsed().as_secs() < 10 {}
        let least = if during { round % (db_files.len() as u64) + 1 } else { 0 };
        while has_mj(&main_dir) && (!during || named_mj(&db_files) < least) {}
        if during {
            sleep(Duration::from_millis(tries % 3 * 5));
        }
        w.kill();
        sleep(Duration::from_millis(50));
        if layout == "relative" {
            let _ = std::env::set_current_dir("C:\\");
        }
        let left = list(&main_dir);
        let n = named_mj(&db_files);
        if left.contains("-mj") != during || !left.contains("-journal") || n < least {
            continue;
        }
        round += 1;
        let expected_v = if during { "0" } else { "1" };
        let right = vec![expected_v; db_files.len()].join(", ");
        let first = state(reader, &db_files);
        if first != right {
            let then = state(writer, &db_files);
            let again = state(reader, &db_files);
            let mut what: Vec<&str> = first.split(", ").filter(|v| !right.contains(v)).collect();
            what.sort();
            what.dedup();
            let word = if what.iter().all(|v| v.starts_with("error ")) { "refused" } else { "WRONG" };
            let healed = if then == right && again == right { "right" } else { "WRONG" };
            *bad.entry(format!("{word}: {}; healed: {healed}", what.join(" and "))).or_default() += 1;
        }
    }
    let expected_v = if during { "0" } else { "1" };
    let right = match layout {
        "five" => vec![expected_v; 5].join(", "),
        _ => vec![expected_v; 2].join(", "),
    };
    if bad.is_empty() {
        println!("all {ROUNDS} times consistent: {right}");
    }
    for (what, _) in bad {
        println!("{what}");
    }
}
