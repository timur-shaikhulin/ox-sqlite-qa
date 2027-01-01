//! The Nth allocation, read, write, sync or truncate fails, for each N.
//!   nth sweep BASE OUT KINDS SCENARIOS   (comma separated, or "all")
//!   nth one BASE orig|ox SCENARIO JOURNAL KIND once|stays N
//!   nth selftest BASE
//! Each run of an engine is a process of its own (fork), and so is each look at the files.
mod engines;
mod scenarios;
use engines::*;
use scenarios::*;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_int;
use std::fmt::Write as _;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::time::Instant;

extern "C" {
    fn fork() -> c_int;
    fn waitpid(pid: c_int, st: *mut c_int, o: c_int) -> c_int;
    fn _exit(rc: c_int) -> !;
    fn alarm(s: u32) -> u32;
    fn mmap(a: *mut u8, n: usize, p: c_int, f: c_int, fd: c_int, o: i64) -> *mut u8;
    fn munmap(a: *mut u8, n: usize) -> c_int;
}

/// Runs `f` in a child. What it said, up to where it got, and how it ended: "" or CRASH, HANG.
const SHARED: usize = 1 << 16;
struct Said(*mut u8);
impl Said {
    fn set(&self, s: &str) {
        let n = s.len().min(SHARED - 8);
        unsafe {
            (self.0 as *mut u64).write_volatile(0);
            std::ptr::copy_nonoverlapping(s.as_ptr(), self.0.add(8), n);
            (self.0 as *mut u64).write_volatile(n as u64);
        }
    }
}
fn child(f: impl FnOnce(&Said)) -> (String, String) {
    unsafe {
        let p = mmap(std::ptr::null_mut(), SHARED, 3, 0x21, -1, 0);
        assert!(p as isize != -1);
        let pid = fork();
        assert!(pid >= 0, "fork");
        if pid == 0 {
            alarm(90);
            let said = Said(p);
            let r = catch_unwind(AssertUnwindSafe(|| f(&said)));
            disarm();
            _exit(if r.is_ok() { 0 } else { 77 });
        }
        let mut st = 0;
        waitpid(pid, &mut st, 0);
        let n = (p as *const u64).read_volatile() as usize;
        let s = String::from_utf8_lossy(std::slice::from_raw_parts(p.add(8), n)).into_owned();
        munmap(p, SHARED);
        let end = match (st & 127, st >> 8) {
            (0, 0) => String::new(),
            (14, _) => "HANG: not done after 90 s".into(),
            (0, rc) => format!("CRASH: exit {rc}"),
            (sig, _) => format!("CRASH: signal {sig}"),
        };
        (s, end)
    }
}

// ---------------------------------------------------------------- a program that writes

#[derive(Default)]
struct Trace { text: String, problems: Vec<String>, lo: i64, hi: i64, visible: bool }
impl Trace {
    fn step(&mut self, said: &Said, what: &str, rc: i32) {
        if rc != 0 { self.visible = true; }
        let _ = write!(self.text, "{what}:{rc} ");
        said.set(&self.text);
    }
}
fn fill(sql: &str, n: i64, dir: &str) -> String {
    sql.replace("{n}", &n.to_string()).replace("{m}", &(n + 1).to_string()).replace("{dir}", dir)
}

/// One try of the transaction. False: it failed, and was rolled back.
fn attempt(e: &mut dyn Engine, sc: &Scenario, dir: &str, t: &mut Trace, said: &Said) -> bool {
    let n = match int(e, "SELECT n FROM c") { Ok(n) => n, Err(rc) => { t.step(said, "n", rc); return false; } };
    let _ = write!(t.text, "n={n} ");
    if n < t.lo || n > t.hi { t.problems.push(format!("LIVE: the program reads state {n}, it must be {} to {}", t.lo, t.hi)); }
    for (i, sql) in sc.tx.iter().enumerate() {
        let must_fail = sql.starts_with('!');
        let rc = e.exec(&fill(sql.trim_start_matches('!'), n, dir));
        if rc == 0 || (must_fail && rc & 0xff == 19) { continue; }
        t.step(said, &format!("tx{i}"), rc);
        // the last statement commits: if it fails, both states are right
        if i + 1 == sc.tx.len() { t.hi = t.hi.max(n + 1); }
        if !e.autocommit() { let rc = e.exec("ROLLBACK"); t.step(said, "rollback", rc); }
        return false;
    }
    (t.lo, t.hi) = (n + 1, n + 1);
    t.step(said, "tx", 0);
    true
}

fn program(e: &mut dyn Engine, sc: &Scenario, dir: &str, journal: &str, t: &mut Trace, said: &Said, full_read: &dyn Fn() -> bool) {
    let path = format!("{dir}/db");
    let mut rc = e.open(&path, sc.vfs_unix);
    t.step(said, "open", rc);
    if rc != 0 {
        e.close();
        rc = e.open(&path, sc.vfs_unix);
        t.step(said, "open", rc);
        if rc != 0 { e.close(); return; }
    }
    let mode = format!("PRAGMA journal_mode={journal}");
    let conn = sc.conn.iter().copied().chain((journal == "truncate" || journal == "persist").then_some(mode.as_str()));
    for sql in conn {
        let sql = fill(sql, 0, dir);
        let mut rc = e.exec(&sql);
        if rc != 0 { t.step(said, "set", rc); rc = e.exec(&sql); }
        if rc != 0 { t.step(said, "set", rc); }
    }
    for s in sc.steps {
        if *s == "T" {
            // what a program does: once more
            if !attempt(e, sc, dir, t, said) { attempt(e, sc, dir, t, said); }
        } else {
            let rc = e.exec(s);
            t.step(said, s.split([' ', '(']).next_back().unwrap_or(s).trim_end_matches(')'), rc);
        }
    }
    // the connection that met the fault reads everything (not when it is not over yet)
    if full_read() {
        match (digest(e), int(e, "SELECT n FROM c")) {
            (Ok(d), Ok(n)) => { let _ = write!(t.text, "read={n}:{d:x} "); }
            (Err(rc), _) | (_, Err(rc)) => t.step(said, "read", rc),
        }
    }
    let rc = e.close();
    t.step(said, "close", rc);
}

/// Leaves the database as a killed program does: one transaction is committed, and a second one
/// has written to the files.
fn crash(ox: bool, sc: &Scenario, dir: &str) {
    let (said, end) = child(|said| {
        let mut e = engine(ox);
        let mut t = Trace::default();
        assert_eq!(e.open(&format!("{dir}/db"), false), 0);
        for s in sc.conn { assert_eq!(e.exec(s), 0); }
        assert!(attempt(&mut *e, sc, dir, &mut t, said));
        for s in ["BEGIN", "UPDATE t SET b=b||'zzzz', a='lost'", "DELETE FROM t WHERE id%3=0"] { assert_eq!(e.exec(s), 0); }
        unsafe { _exit(0) }
    });
    assert_eq!(end, "", "crash: {said}");
}

// ---------------------------------------------------------------- the judges

fn judge_db(e: &mut dyn Engine, path: &str) -> Result<u64, String> {
    let rc = e.open(path, false);
    if rc != 0 { return Err(format!("DAMAGED: cannot be opened: {rc}")); }
    let mut all = String::new();
    let rc = e.rows("PRAGMA integrity_check", &mut |r| { all.push_str(&String::from_utf8_lossy(&r[0].1)); all.push(' ') });
    if rc != 0 { return Err(format!("DAMAGED: integrity_check gives error {rc}")); }
    if all != "ok " { return Err(format!("DAMAGED: integrity_check: {}", all.chars().take(300).collect::<String>())); }
    let d = digest(e).map_err(|rc| format!("DAMAGED: reading gives error {rc}"))?;
    match e.close() { 0 => Ok(d), rc => Err(format!("DAMAGED: close gives {rc}")) }
}

type States = Vec<(u64, u64)>;
fn places(st: &States, d: u64, aux: bool) -> Option<i64> {
    st.iter().position(|s| (if aux { s.1 } else { s.0 }) == d).map(|i| i as i64)
}

/// What an engine finds in the files: the number of the state, or what is wrong.
fn judge(ox: bool, sc: &Scenario, dir: &str, st: &States, lo: i64, hi: i64) -> Result<i64, String> {
    let (said, end) = child(|said| {
        let look = |path: &str, aux: bool| -> Result<i64, String> {
            let d = judge_db(&mut *engine(ox), path)?;
            places(st, d, aux).ok_or_else(|| "MIXED: the content is no state before or after a transaction".to_string())
        };
        let r = look(&format!("{dir}/db"), false).and_then(|a| {
            if sc.aux {
                let b = look(&format!("{dir}/aux.db"), true).map_err(|e| format!("{e} (attached file)"))?;
                if a != b { return Err(format!("HALF: the main file has state {a}, the attached file {b}")); }
            }
            Ok(a)
        });
        said.set(&match r { Ok(n) => format!("ok {n}"), Err(e) => e });
    });
    if !end.is_empty() { return Err(format!("{end} in the judge")); }
    let Some(n) = said.strip_prefix("ok ") else { return Err(said) };
    let n: i64 = n.parse().unwrap();
    if n < lo { return Err(format!("LOST: a commit that was reported as done is not there: state {n}, must be {lo} to {hi}")); }
    if n > hi { return Err(format!("UNCOMMITTED: a transaction that never got to its commit is there: state {n}, must be {lo} to {hi}")); }
    Ok(n)
}

/// What ox-sqlite's docs/limitations.md tells who opens the file of a killed program with another
/// SQLite program, word for word.
const DOCUMENTED: &str = r#"rmdir app.db-journal
mv app.db-journal/* app.db-hot && rm -d app.db-journal && mv app.db-hot app.db-journal
rmdir "$(readlink app.db-journal)" && rm app.db-journal"#;
fn is_folder(dir: &str, db: &str) -> bool { fs::symlink_metadata(format!("{dir}/{db}-journal")).is_ok_and(|m| !m.is_file()) }
fn as_documented(dir: &str) {
    for db in ["db", "aux.db"] {
        if is_folder(dir, db) {
            let _ = std::process::Command::new("sh").arg("-c").arg(DOCUMENTED.replace("app.db", db)).current_dir(dir)
                .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
        }
    }
}

fn copy_all(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().map(|e| e.unwrap()) {
        let (p, q, t) = (e.path(), to.join(e.file_name()), e.file_type().unwrap());
        if t.is_dir() { copy_all(&p, &q) }
        else if t.is_symlink() { std::os::unix::fs::symlink(fs::read_link(&p).unwrap(), &q).unwrap() }
        else { fs::copy(&p, &q).unwrap(); }
    }
}
fn empty(dir: &str) { let _ = fs::remove_dir_all(dir); fs::create_dir_all(dir).unwrap(); }

// ---------------------------------------------------------------- one run

/// A scenario in one journal mode: the prepared files, and the states a file can be in.
struct Case { sc: &'static Scenario, journal: &'static str, seed: String, states: States }

fn prepare(base: &str, sc: &'static Scenario, journal: &'static str) -> Case {
    let seed = format!("{base}/seed/{}-{journal}", sc.name);
    empty(&seed);
    let wal = if journal == "wal" { "PRAGMA journal_mode=WAL;" } else { "" };
    let (said, end) = child(|_| {
        for f in if sc.aux { vec!["db", "aux.db"] } else { vec!["db"] } {
            let mut e = C::new();
            assert_eq!(e.open(&format!("{seed}/{f}"), false), 0);
            let sql = format!("PRAGMA page_size=1024; {} {wal} {TABLES} {}", sc.first, sc.seed);
            assert_eq!(e.exec(&sql), 0, "seed of {}", sc.name);
            assert_eq!(e.close(), 0);
        }
    });
    assert_eq!(end, "", "{said}");
    // the states: the transaction 0, 1, 2, ... times, by SQLite in C without any fault
    let most = 1 + 2 * sc.steps.iter().filter(|s| **s == "T").count();
    let d = format!("{base}/states");
    empty(&d);
    copy_all(Path::new(&seed), Path::new(&d));
    let (said, end) = child(|said| {
        let mut all = String::new();
        for i in 0..=most {
            if i > 0 {
                let mut e = C::new();
                let mut t = Trace { hi: 99, ..Default::default() };
                assert_eq!(e.open(&format!("{d}/db"), false), 0);
                for s in sc.conn { assert_eq!(e.exec(&fill(s, 0, &d)), 0); }
                assert!(attempt(&mut e, sc, &d, &mut t, said), "{}: {}", sc.name, t.text);
                assert_eq!(e.close(), 0);
            }
            let a = judge_db(&mut C::new(), &format!("{d}/db")).unwrap();
            let b = if sc.aux { judge_db(&mut C::new(), &format!("{d}/aux.db")).unwrap() } else { 0 };
            let _ = write!(all, "{a} {b} ");
        }
        said.set(&all);
    });
    assert_eq!(end, "", "states of {}: {said}", sc.name);
    let v: Vec<u64> = said.split_whitespace().map(|x| x.parse().unwrap()).collect();
    let states: States = v.chunks(2).map(|c| (c[0], c[1])).collect();
    assert_eq!(states.iter().collect::<BTreeSet<_>>().len(), most + 1, "the states differ");
    Case { sc, journal, seed, states }
}

#[derive(Clone, Default)]
struct Outcome { count: i64, fired: i64, first: String, trace: String, problems: Vec<String>, memory: i64, folder: bool, late: bool, visible: bool }

type Wrap<'a> = dyn Fn(Box<dyn Engine>) -> Box<dyn Engine> + 'a;
type Meddle<'a> = dyn Fn(&str) + 'a;
fn plain(e: Box<dyn Engine>) -> Box<dyn Engine> { e }

#[allow(clippy::too_many_arguments)]
fn run(c: &Case, w: &str, ox: bool, kind: &str, stay: bool, n: i64, wrap: &Wrap, meddle: &Meddle, trace: bool) -> Outcome {
    let (dir, snap) = (format!("{w}/d"), format!("{w}/s"));
    empty(&dir);
    copy_all(Path::new(&c.seed), Path::new(&dir));
    fs::create_dir(format!("{dir}/tmp")).unwrap();
    std::env::set_var("SQLITE_TMPDIR", format!("{dir}/tmp"));
    let start = (c.sc.crash > 0) as i64;
    if c.sc.crash > 0 { crash(ox && c.sc.crash == 1, c.sc, &dir); }

    let (said, end) = child(|said| {
        let mut e = wrap(engine(ox));
        let before = e.memory_used();
        let mut t = Trace { lo: start, hi: start, ..Default::default() };
        if trace { unsafe { nth_trace(1) } }
        arm(kind, n, stay, &dir);
        let r = catch_unwind(AssertUnwindSafe(|| {
            program(&mut *e, c.sc, &dir, c.journal, &mut t, said, &|| !stay && n > 0 && counted(kind, ox).1 > 0)
        }));
        disarm();
        let (count, fired, first) = counted(kind, ox);
        if let Err(p) = r {
            let s = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            t.problems.push(format!("PANIC: {}", s.replace(['\n', '\t', '|'], " ").chars().take(600).collect::<String>()));
        }
        let memory = catch_unwind(AssertUnwindSafe(|| e.memory_used())).unwrap_or(0) - before;
        said.set(&format!("DONE\t{count}\t{fired}\t{first}\t{}\t{}\t{memory}\t{}\t{}\t{}", t.lo, t.hi, t.visible, t.text, t.problems.join("|")));
        let _ = catch_unwind(AssertUnwindSafe(|| drop(e)));
    });
    let f: Vec<&str> = said.split('\t').collect();
    let mut o = Outcome::default();
    if f[0] != "DONE" || !end.is_empty() {
        // (what it had reached is not known: the file must still be whole)
        o.problems.push(format!("{end} after: {said}"));
        o.trace = said.clone();
        o.fired = 1;
    }
    let (mut lo, mut hi) = (start, c.states.len() as i64);
    if f[0] == "DONE" {
        (o.count, o.fired, o.first) = (f[1].parse().unwrap(), f[2].parse().unwrap(), f[3].into());
        (lo, hi, o.memory) = (f[4].parse().unwrap(), f[5].parse().unwrap(), f[6].parse().unwrap());
        (o.visible, o.trace) = (f[7] == "true", f[8].into());
        o.problems.extend(f[9].split('|').filter(|s| !s.is_empty()).map(String::from));
        // what the same connection read at its end
        if let Some((n, d)) = o.trace.split_whitespace().find_map(|s| s.strip_prefix("read=")).and_then(|s| s.split_once(':')) {
            let (n, d) = (n.parse::<i64>().unwrap(), u64::from_str_radix(d, 16).unwrap());
            if places(&c.states, d, false) != Some(n) { o.problems.push(format!("LIVE-MIXED: what the program reads itself is not state {n}")); }
            if n < lo || n > hi { o.problems.push(format!("LIVE: the program reads state {n} at its end, it must be {lo} to {hi}")); }
        }
    }
    if let Some(i) = o.trace.find("read=") {
        let end = o.trace[i..].find(' ').map_or(o.trace.len(), |k| i + k);
        o.trace.replace_range(i..end, "read");
    }
    meddle(&dir);
    o.folder = is_folder(&dir, "db") || is_folder(&dir, "aux.db");
    if ox {
        // The next program is one with ox-sqlite, at the place itself; then SQLite in C looks.
        let _ = fs::remove_dir_all(&snap);
        copy_all(Path::new(&dir), Path::new(&snap));
        let a = judge(true, c.sc, &dir, &c.states, lo, hi);
        if let Err(e) = &a { o.problems.push(format!("ox-sqlite reopens it: {e}")); }
        match judge(false, c.sc, &dir, &c.states, lo, hi) {
            Err(e) => o.problems.push(format!("after ox-sqlite opened and closed it: {e}")),
            Ok(n) => if a.as_ref().is_ok_and(|a| *a != n) { o.problems.push(format!("CHANGED: ox-sqlite reads state {a:?}, SQLite then {n}")) },
        }
        fs::remove_dir_all(&dir).unwrap();
        fs::rename(&snap, &dir).unwrap();
        as_documented(&dir);
    }
    match judge(false, c.sc, &dir, &c.states, lo, hi) {
        Err(e) => o.problems.push(e),
        Ok(n) => o.late = n > lo,
    }
    o
}

// ---------------------------------------------------------------- every N

/// "pread db-journal/1f-22-6 1024@2048" -> "pread db-journal/#"
fn general(call: &str) -> String {
    let name = call.rsplit_once(' ').map_or(call, |c| c.0);
    name.split_once('/').map_or(name.to_string(), |(a, _)| format!("{a}/#"))
}

fn sweep(base: &str, out: &str, kinds: &[&str], names: &str) -> bool {
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut bad = 0;
    let mut tsv = String::from("scenario\tjournal\tfault\tthen\tengine\tN_last\truns\tfault_happened\tnot_reached\tno_error_seen\tfailed_commit_is_there\tfolder_left\tmemory_left\tPROBLEMS\tms_each\n");
    let mut notes = String::new();
    let mut silent = String::new();
    let (mut runs, started) = ([0i64; 2], Instant::now());
    for sc in ALL.iter().filter(|s| names == "all" || names.split(',').any(|n| n == s.name)) {
        for journal in sc.journals {
            let c = prepare(base, sc, journal);
            for kind in kinds {
                // how many there are without a fault, twice: the same each time?
                let w0 = format!("{base}/w0");
                let total: Vec<i64> = [false, true].iter().map(|ox| {
                    let a = run(&c, &w0, *ox, kind, false, 0, &plain, &|_| (), false);
                    let b = run(&c, &w0, *ox, kind, false, 0, &plain, &|_| (), false);
                    let name = if *ox { "ox" } else { "orig" };
                    for o in [&a, &b] {
                        if !o.problems.is_empty() || o.visible { println!("NO FAULT, {}/{journal} {name}: {} {:?}", sc.name, o.trace, o.problems); bad += 1; }
                    }
                    if a.count != b.count { println!("NOTE {}/{journal}/{kind} {name}: {} and {} calls without a fault", sc.name, a.count, b.count); }
                    a.count.max(b.count)
                }).collect();
                for stay in [false, true] {
                    let t0 = Instant::now();
                    let pids: Vec<c_int> = (0..workers).map(|w| unsafe {
                        let pid = fork();
                        assert!(pid >= 0);
                        if pid != 0 { return pid; }
                        let r = catch_unwind(AssertUnwindSafe(|| {
                            let mut res = String::new();
                            for ox in [false, true] {
                                let last = total[ox as usize];
                                let mut go = |n: i64| {
                                    let mut o = run(&c, &format!("{base}/w{w}"), ox, kind, stay, n, &plain, &|_| (), false);
                                    if !o.problems.is_empty() {
                                        let again = (0..2).filter(|_| !run(&c, &format!("{base}/w{w}"), ox, kind, stay, n, &plain, &|_| (), false).problems.is_empty()).count();
                                        o.problems.push(format!("(again in {again} of 2 more runs)"));
                                    }
                                    let _ = writeln!(res, "{}\t{n}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", ox as u8, o.fired, o.first, o.trace, o.memory, o.folder, o.late, o.visible, o.problems.join(" | "));
                                    o.fired > 0
                                };
                                (1..=last).filter(|n| *n as usize % workers == w).for_each(|n| { go(n); });
                                // and on until the scenario gets to its end without it
                                if w == 0 {
                                    let mut n = last + 1;
                                    while go(n) { n += 1; if n > last + 2000 { panic!("no end of N"); } }
                                }
                            }
                            fs::write(format!("{base}/res{w}"), res).unwrap();
                        }));
                        _exit(r.is_err() as c_int)
                    }).collect();
                    for p in pids {
                        let mut st = 0;
                        unsafe { waitpid(p, &mut st, 0) };
                        if st != 0 { println!("HARNESS: a worker ended with {st}"); bad += 1; }
                    }
                    let took = t0.elapsed().as_secs_f64();
                    let mut all: [BTreeMap<i64, Vec<String>>; 2] = Default::default();
                    for w in 0..workers {
                        let p = format!("{base}/res{w}");
                        for l in fs::read_to_string(&p).unwrap_or_default().lines() {
                            let f: Vec<String> = l.split('\t').map(String::from).collect();
                            all[(f[0] == "1") as usize].insert(f[1].parse().unwrap(), f);
                        }
                        let _ = fs::remove_file(p);
                    }
                    let then = if stay { "stays" } else { "once" };
                    for ox in [0, 1] {
                        let (name, m) = (["orig", "ox"][ox], &all[ox]);
                        let fired = m.values().filter(|f| f[2] != "0").count();
                        let missed = (1..=total[ox]).filter(|n| m.get(n).is_none_or(|f| f[2] == "0")).count();
                        let per = |i: usize, v: &str| m.values().filter(|f| f[2] != "0" && f[i] == v).count();
                        let leaks = m.values().filter(|f| f[5] != "0").count();
                        let wrong: Vec<_> = m.values().filter(|f| !f[9].is_empty()).collect();
                        let last = m.values().filter(|f| f[2] != "0").filter_map(|f| f[1].parse::<i64>().ok()).max().unwrap_or(0);
                        runs[ox] += m.len() as i64;
                        let _ = writeln!(tsv, "{}\t{journal}\t{kind}\t{then}\t{name}\t{last}\t{}\t{fired}\t{missed}\t{}\t{}\t{}\t{leaks}\t{}\t{:.1}",
                            sc.name, m.len(), per(8, "false"), per(7, "true"), per(6, "true"), wrong.len(), took * 1000.0 * workers as f64 / (all[0].len() + all[1].len()).max(1) as f64);
                        for f in wrong.iter().take(6) {
                            println!("PROBLEM {}/{journal}/{kind}/{then} {name} N={} [{}]: {} -- {}", sc.name, f[1], f[3], f[9], f[4]);
                        }
                        if wrong.len() > 6 { println!("  ... {} more of these", wrong.len() - 6); }
                        bad += wrong.len();
                        if missed > 0 { println!("HARNESS: {}/{journal}/{kind}/{then} {name}: {missed} of 1..{} not reached", sc.name, total[ox]); bad += 1; }
                        // one call failed, the connection was closed, and the folder is still there
                        for f in m.values().filter(|f| !stay && f[6] == "true").take(5) {
                            println!("FOLDER STAYS {}/{journal}/{kind}/{then} N={} [{}] -- {}", sc.name, f[1], f[3], f[4]);
                        }
                        if total[ox] == 0 && *kind != "truncate" { println!("HARNESS: {}/{journal}/{kind} {name}: none counted", sc.name); bad += 1; }
                    }
                    // the calls whose failure no program was told of (numbers in them left out)
                    if *kind != "alloc" && !stay {
                        let mut quiet: BTreeMap<String, [i64; 2]> = BTreeMap::new();
                        for ox in [0, 1] {
                            for f in all[ox].values().filter(|f| f[2] != "0" && f[8] == "false") { quiet.entry(general(&f[3])).or_default()[ox] += 1; }
                        }
                        for (call, n) in quiet { let _ = writeln!(silent, "{}/{journal}/{kind}\t{call}\t{}\t{}", sc.name, n[0], n[1]); }
                    }
                    // the same answers as SQLite in C? Allocations N by N; the calls on files are not the same
                    // ones, so there: a course that C has with no N
                    let show = |f: &[String]| format!("{}{}", f[4].trim(), if f[5] == "0" { String::new() } else { format!(" memory left {}", f[5]) });
                    if *kind == "alloc" {
                        let diff: Vec<_> = all[1].iter().filter(|(n, f)| all[0].get(n).is_none_or(|g| show(g) != show(f))).collect();
                        let _ = writeln!(notes, "{}/{journal}/{kind}/{then}: {} allocations in C, {} in ox; {} of {} N with another course than in C", sc.name, total[0], total[1], diff.len(), all[1].len());
                        bad += diff.len();
                        for (n, f) in diff.iter().take(5) { let _ = writeln!(notes, "  N={n}\n    C:  {}\n    ox: {}", all[0].get(n).map_or("-".into(), |g| show(g)), show(f)); }
                    } else {
                        let sets: Vec<BTreeMap<String, i64>> = all.iter().map(|m| m.iter().rev().map(|(n, f)| (show(f), *n)).collect()).collect();
                        let only: Vec<_> = sets[1].iter().filter(|(s, _)| !sets[0].contains_key(*s)).collect();
                        let _ = writeln!(notes, "{}/{journal}/{kind}/{then}: {} calls in C, {} in ox; {} of {} different courses not seen in C", sc.name, total[0], total[1], only.len(), sets[1].len());
                        for (s, n) in &only {
                            // calls that SQLite in C does not make (see README.md)
                            let first = &all[1][n][3];
                            let silent_read = first.starts_with("pread ") && all[1][n][8] == "false";
                            let known = silent_read || (first.starts_with("pwrite ") && first.contains("-shm "));
                            if !known { bad += 1; }
                            let _ = writeln!(notes, "  {}N={n} [{first}]\n    ox: {s}", if known { "known: " } else { "NEW COURSE: " });
                        }
                    }
                }
            }
            println!("done {}/{journal} at {:.0} s", sc.name, started.elapsed().as_secs_f64());
            let _ = fs::write(out, &tsv);
        }
    }
    fs::write(out, &tsv).unwrap();
    println!("=== calls that failed once and no statement gave an error: how many N in C, in ox\n{silent}");
    println!("=== other courses than in SQLite's C (codes of each step)\n{notes}");
    println!("RUNS: {} of SQLite in C, {} of ox-sqlite; {bad} problems", runs[0], runs[1]);
    bad == 0
}

// ---------------------------------------------------------------- can the check fail?

/// An engine with a planted fault.
struct Bad(Box<dyn Engine>, u8);
impl Engine for Bad {
    fn open(&mut self, p: &str, unix: bool) -> i32 { self.0.open(p, unix) }
    fn exec(&mut self, sql: &str) -> i32 {
        match self.1 {
            1 if sql == "COMMIT" => { self.0.exec("ROLLBACK"); 0 }
            2 if sql.starts_with("DELETE") => 0,
            3 if sql.starts_with("UPDATE c") => { self.0.exec(sql); self.0.exec("COMMIT"); 10 }
            4 if sql == "COMMIT" => panic!("planted"),
            5 if sql == "COMMIT" => std::process::abort(),
            6 if sql == "COMMIT" => { self.0.exec(sql); 0 }
            _ => self.0.exec(sql),
        }
    }
    fn rows(&mut self, s: &str, f: &mut dyn FnMut(Row)) -> i32 { self.0.rows(s, f) }
    fn autocommit(&mut self) -> bool { self.0.autocommit() }
    fn close(&mut self) -> i32 { self.0.close() }
    fn memory_used(&mut self) -> i64 { self.0.memory_used() }
}

fn selftest(base: &str) -> bool {
    let mut ok = true;
    let find = |name: &str| ALL.iter().find(|s| s.name == name).unwrap();
    let (txn, rec, att) = (prepare(base, find("txn"), "delete"), prepare(base, find("recover"), "delete"), prepare(base, find("attach"), "delete"));
    let w = format!("{base}/w0");
    let mut case = |what: &str, want: &str, o: Outcome| {
        let good = if want.is_empty() { o.problems.is_empty() } else { o.problems.iter().any(|p| p.contains(want)) };
        println!("SELFTEST {} {what}: wanted {}, found {:?}", if good { "ok  " } else { "FAIL" }, if want.is_empty() { "nothing" } else { want }, o.problems);
        ok &= good;
    };
    for ox in [false, true] {
        let e = if ox { "ox" } else { "orig" };
        let go = |c: &Case, b: u8, m: &Meddle| run(c, &w, ox, "read", false, 0, &move |e| Box::new(Bad(e, b)), m, false);
        case(&format!("{e}: nothing planted"), "", go(&txn, 0, &|_| ()));
        case(&format!("{e}: COMMIT says ok and rolls back"), "LOST", go(&txn, 1, &|_| ()));
        case(&format!("{e}: a part of the transaction is left out"), "MIXED", go(&txn, 2, &|_| ()));
        case(&format!("{e}: committed before the error"), "UNCOMMITTED", go(&txn, 3, &|_| ()));
        case(&format!("{e}: a panic"), "PANIC: planted", go(&txn, 4, &|_| ()));
        case(&format!("{e}: an abort"), "CRASH: signal 6", go(&txn, 5, &|_| ()));
        case(&format!("{e}: bytes of a page overwritten"), "DAMAGED", go(&txn, 0, &|d| {
            use std::os::unix::fs::FileExt;
            fs::OpenOptions::new().write(true).open(format!("{d}/db")).unwrap().write_all_at(&[0xa5; 300], 1024 * 3).unwrap();
        }));
        case(&format!("{e}: the attached file is an older one"), "HALF", go(&att, 0, &|d| { fs::copy(format!("{}/aux.db", att.seed), format!("{d}/aux.db")).unwrap(); }));
    }
    // the journal of a killed program is taken away: what it left must not pass
    let dir = format!("{w}/d");
    for ox in [false, true] {
        empty(&dir);
        copy_all(Path::new(&rec.seed), Path::new(&dir));
        crash(ox, rec.sc, &dir);
        let j = format!("{dir}/db-journal");
        let had = fs::symlink_metadata(&j).is_ok();
        let _ = fs::remove_file(&j);
        let _ = fs::remove_dir_all(&j);
        let r = judge(false, rec.sc, &dir, &rec.states, 1, 1);
        case(&format!("killed {}, journal (there: {had}) deleted", if ox { "ox" } else { "orig" }), "", Outcome { problems: if had && r.is_err() { vec![] } else { vec![format!("{r:?}")] }, ..Default::default() });
    }
    // an engine that forgets to say that the commit failed: seen only with a fault, for each N
    for ox in [false, true] {
        let total = run(&txn, &w, ox, "write", false, 0, &plain, &|_| (), false).count;
        let found = (1..=total).filter(|n| !run(&txn, &w, ox, "write", false, *n, &|e| Box::new(Bad(e, 6)), &|_| (), false).problems.is_empty()).count();
        println!("SELFTEST {} {}: a failed COMMIT says ok: {found} of {total} N noticed", if found > 0 { "ok  " } else { "FAIL" }, if ox { "ox" } else { "orig" });
        ok &= found > 0;
    }
    // writes that are reported as done and are not
    for ox in [false, true] {
        let total = run(&txn, &w, ox, "lie", false, 0, &plain, &|_| (), false).count;
        let found = (1..=total).filter(|n| !run(&txn, &w, ox, "lie", false, *n, &plain, &|_| (), false).problems.is_empty()).count();
        println!("SELFTEST {} {}: a write is left out and reported as done: {found} of {total} N noticed", if found > 0 { "ok  " } else { "FAIL" }, if ox { "ox" } else { "orig" });
        ok &= found > 0;
    }
    ok
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let base = a[2].as_str();
    // (the place of a panic is worth a line too)
    std::panic::set_hook(Box::new(|i| {
        let m = i.payload_as_str().unwrap_or_default().replace('\n', " ");
        eprintln!("panic at {}: {}", i.location().map(|l| l.to_string()).unwrap_or_default(), m.chars().take(300).collect::<String>())
    }));
    fs::create_dir_all(base).unwrap();
    let good = match a[1].as_str() {
        "sweep" => sweep(base, &a[3], &a[4].split(',').collect::<Vec<_>>(), &a[5]),
        "selftest" => selftest(base),
        "one" => {
            let sc = ALL.iter().find(|s| s.name == a[4]).expect("scenario");
            let c = prepare(base, sc, sc.journals.iter().find(|j| **j == a[5]).expect("journal"));
            let o = run(&c, &format!("{base}/w0"), a[3] == "ox", &a[6], a[7] == "stays", a[8].parse().unwrap(), &plain, &|_| (), true);
            println!("ONE {} [{}] {} of {} failed\n  {}\n  problems: {:?}", a[3..].join(" "), o.first, o.fired, o.count, o.trace, o.problems);
            o.problems.is_empty()
        }
        _ => panic!("usage"),
    };
    std::process::exit(if good { 0 } else { 1 });
}
