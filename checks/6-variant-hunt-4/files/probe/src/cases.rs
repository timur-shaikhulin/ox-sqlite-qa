//! The cases. `db` and `second` are DIR/a.db and DIR/b.db.
use crate::tools::*;
use rusqlite::{Connection, FileControl, OpenFlags, Result};
use std::ffi::{c_char, c_int, CString};
use std::fs;
use std::os::unix::fs::symlink;
use std::time::{Duration, Instant};

extern "C" {
    fn fork() -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn _exit(code: c_int) -> !;
    fn mkfifo(path: *const c_char, mode: u32) -> c_int;
    fn umask(mode: u32) -> u32;
}

/// A file control with a number: the number after it, or the error.
macro_rules! control {
    ($c:expr, $op:ident, $value:expr) => {{
        let mut v = $value;
        match $c.file_control(Some("main"), FileControl::$op(&mut v)) {
            Ok(()) => v.to_string(),
            Err(e) => err(&e),
        }
    }};
}

const JOURNAL_MODES: [&str; 4] = ["DELETE", "TRUNCATE", "PERSIST", "MEMORY"];

fn busy(e: &rusqlite::Error) -> bool {
    e.sqlite_extended_error_code() == Some(5)
}

/// Threads that each have an engine of their own (an in-memory main database)
/// and insert into one attached file; a refused insert is tried again.
fn threads(uri: &str, mode: &str) -> Result<String> {
    attached(uri)?.execute_batch(&format!(
        "PRAGMA x.journal_mode={mode}; CREATE TABLE x.t(x INTEGER PRIMARY KEY, y);"
    ))?;
    let end = Instant::now() + Duration::from_secs(40);
    let said: Vec<String> = std::thread::scope(|s| {
        let all: Vec<_> = (0..4i64)
            .map(|n| {
                s.spawn(move || {
                    // (ATTACH reads the schema, so it may be refused as well)
                    let c = loop {
                        match attached(uri) {
                            Ok(c) => break c,
                            Err(e) if busy(&e) && Instant::now() < end => {
                                std::thread::sleep(Duration::from_millis(1));
                            }
                            Err(e) => return format!("open:{}", err(&e)),
                        }
                    };
                    let _ = c.execute_batch(&format!(
                        "PRAGMA x.synchronous=OFF; PRAGMA x.journal_mode={mode};"
                    ));
                    for i in 0..60i64 {
                        loop {
                            let k = n * 1000 + i;
                            match c.execute("INSERT INTO x.t VALUES (?1, 1)", [k]) {
                                Ok(_) => break,
                                Err(e) if busy(&e) => {
                                    if Instant::now() > end {
                                        return "still busy after 40 s".to_string();
                                    }
                                    std::thread::sleep(Duration::from_millis(1));
                                }
                                Err(e) => return format!("insert {i}: {}", err(&e)),
                            }
                        }
                    }
                    "ok".to_string()
                })
            })
            .collect();
        all.into_iter()
            .map(|t| t.join().unwrap_or_else(|_| "panic".to_string()))
            .collect()
    });
    let c = attached(uri)?;
    Ok(format!(
        "{} rows={} {}",
        said.join(","),
        get(&c, "SELECT count(*) || '/' || sum(y) FROM x.t"),
        get(&c, "PRAGMA x.integrity_check")
    ))
}

/// Opens `n` databases one after the other and keeps them, each read and
/// written: how many of them worked, and the first error.
fn many_open(dir: &str, n: usize, wal: bool) -> String {
    let mut all = Vec::new();
    for i in 0..n {
        let done = open(&format!("{dir}/{i}.db")).and_then(|c| {
            if wal {
                get(&c, "PRAGMA journal_mode=WAL");
            }
            c.execute_batch("PRAGMA synchronous=OFF; CREATE TABLE t(x); INSERT INTO t VALUES (1)")?;
            Ok(c)
        });
        match done {
            Ok(c) => all.push(c),
            Err(e) => return format!("{} worked, then {}", all.len(), err(&e)),
        }
    }
    format!("{} worked", all.len())
}

/// Takes every descriptor but `free` of what this process may have (see
/// `ulimit -n` in part.sh).
fn leave_free(free: usize) -> Vec<fs::File> {
    let mut v = Vec::new();
    while let Ok(f) = fs::File::open("/dev/null") {
        v.push(f);
        if v.len() > 5000 {
            broken("no limit on descriptors");
        }
    }
    v.truncate(v.len().saturating_sub(free));
    v
}

/// What another process does to a big database in one journal mode before it
/// ends without closing, and what is there afterwards.
fn crash(db: &str, dir: &str, before: &str, held: Option<&Connection>, vfs: &str) -> String {
    let said = child(&format!("crash:{before}"), db, vfs);
    let left = names(dir);
    let see = |c: &Connection| {
        format!(
            "read={} {} insert={}",
            get(c, BIG),
            check(c),
            sql(c, "INSERT INTO t VALUES (0, 'new')")
        )
    };
    let after = match held {
        Some(c) => see(c),
        None if vfs == "-" => open_and(open(db), see),
        None => open_and(open_vfs(db, vfs), see),
    };
    format!("child={said} left={left} {after} {}", names(dir))
}

pub fn run(case: &str, dir: &str) -> Result<String> {
    let db = format!("{dir}/a.db");
    let db = db.as_str();
    let second = format!("{dir}/b.db");
    let second = second.as_str();
    Ok(match case {
        "control_version" => rusqlite::version().to_string(),
        "control_other_process_after_close" => {
            make(db)?;
            let mut out = Vec::new();
            for _ in 0..3 {
                out.push(insert(&open(db)?));
                out.push(child("insert", db, "-"));
            }
            format!("{} {}", out.join(","), count(&open(db)?))
        }

        // ---- the WAL index opened for reading, beside a connection of
        // another engine that has it open for writing
        "shm_read_only_beside_writer" => {
            make_wal(db)?;
            let a = open(db)?;
            let first = insert(&a);
            let m = attached(&format!("file:{db}?readonly_shm=1"))?;
            let read = get(&m, "SELECT count(*) FROM x.t");
            format!("a={first} x={read} a={}", insert(&a))
        }
        "shm_not_writable_beside_writer" => {
            make_wal(db)?;
            let a = open(db)?;
            let first = insert(&a);
            for f in ["", "-wal", "-shm"] {
                deny_writing(&format!("{db}{f}"));
            }
            let m = attached(db)?;
            let read = get(&m, "SELECT count(*) FROM x.t");
            format!("a={first} x={read} a={}", insert(&a))
        }

        // ---- descriptors (part.sh allows 256, or 64)
        "descriptors_150_databases" => many_open(dir, 150, false),
        "descriptors_70_wal_databases" => many_open(dir, 70, true),
        "descriptors_leaked" => {
            let mut out = Vec::new();
            let text = format!("{dir}/text");
            io("write", fs::write(&text, "no database ".repeat(500)));
            make(db)?;
            make_wal(second)?;
            let mut count_of = |what: &str, f: &dyn Fn()| {
                f();
                let before = descriptors();
                for _ in 0..20 {
                    f();
                }
                out.push(format!("{what}={}", descriptors() - before));
            };
            count_of("rollback", &|| {
                let _ = read_write(open(db));
            });
            count_of("wal", &|| {
                let _ = read_write(open(second));
            });
            count_of("read_only", &|| {
                let _ = read_write(open_read_only(db));
            });
            count_of("no_database", &|| {
                let _ = read_write(open(&text));
            });
            count_of("no_directory", &|| {
                let _ = read_write(open(&format!("{dir}/none/x.db")));
            });
            count_of("a_directory", &|| {
                let _ = read_write(open(dir));
            });
            count_of("missing_read_only", &|| {
                let _ = read_write(open_read_only(&format!("{dir}/none.db")));
            });
            count_of("dotfile", &|| {
                let _ = read_write(open_vfs(db, "unix-dotfile"));
            });
            count_of("attached", &|| {
                let c = attached(db);
                let _ = open_and(c, |c| get(c, "SELECT count(*) FROM x.t"));
            });
            count_of("closed_in_a_transaction", &|| {
                if let Ok(c) = open(db) {
                    let _ = c.execute_batch("BEGIN; INSERT INTO t VALUES (1)");
                }
            });
            let c = open(":memory:")?;
            count_of("attach_detach", &|| {
                let _ = c.execute("ATTACH ?1 AS y", [second]);
                let _ = get(&c, "SELECT count(*) FROM y.t");
                let _ = c.execute_batch("DETACH y");
            });
            count_of("attach_fails", &|| {
                let _ = c.execute("ATTACH ?1 AS y", [text.as_str()]);
            });
            count_of("temp", &|| {
                let _ = c.execute_batch(TEMP_FILE);
                let _ = c.execute_batch("DROP TABLE big");
            });
            out.join(" ")
        }
        // (with no descriptor left a journal cannot be opened)
        "descriptors_run_out_write" => {
            make(db)?;
            let c = open(db)?;
            let mut out = vec![insert(&c)];
            for free in [0, 1, 2, 3] {
                let held = leave_free(free);
                out.push(format!("{free}:{}", insert(&c)));
                drop(held);
                out.push(insert(&c));
            }
            format!("{} {} {}", out.join(","), count(&c), check(&c))
        }
        // The original needs one for the file and one for the journal.
        "descriptors_run_out_open" => {
            make(db)?;
            drop(open(db)?);
            let mut out = Vec::new();
            for free in [0, 1, 2, 3] {
                let held = leave_free(free);
                let r = read_write(open(db));
                drop(held);
                out.push(format!("{free}:{r}"));
            }
            format!("{} after:{}", out.join(" "), read_write(open(db)))
        }

        // ---- many WAL databases whose logs stay (a connection that may only
        // read does not remove them). The numbers go to standard error.
        "time_open_after_many_left_logs" => {
            let w = make_crashed_wal(dir, "c")?;
            let mut times = Vec::new();
            for i in 0..5000 {
                let p = format!("{dir}/{i}.db");
                copy(&w, &p);
                copy(&format!("{w}-wal"), &format!("{p}-wal"));
                let start = Instant::now();
                let r = count(&open_read_only(&p)?);
                times.push(start.elapsed().as_micros() as u64);
                if r != "4" {
                    return Ok(format!("database {i}: {r}"));
                }
                let _ = fs::remove_file(format!("{p}-shm"));
            }
            let median = |t: &[u64]| {
                let mut t = t.to_vec();
                t.sort_unstable();
                t[t.len() / 2]
            };
            let (first, last) = (median(&times[20..320]), median(&times[4700..]));
            eprintln!("median of the first {first} us, of the last {last} us");
            format!("over 3x slower at the end: {}", last > 3 * first + 100)
        }

        // ---- a WAL database under a second name while nothing is in its log
        "wal_hard_link_after_truncate" => {
            make_wal(db)?;
            let a = open(db)?;
            let first = insert(&a);
            let log = get(&a, "PRAGMA wal_checkpoint(TRUNCATE)");
            io("link", fs::hard_link(db, second));
            let b = open_and(open(second), count);
            format!("a={first} busy={log} b={b} a={}", count(&a))
        }
        "wal_renamed_after_truncate" => {
            make_wal(db)?;
            let a = open(db)?;
            let first = insert(&a);
            let log = get(&a, "PRAGMA wal_checkpoint(TRUNCATE)");
            io("rename", fs::rename(db, second));
            let b = open_and(open(second), count);
            format!("a={first} busy={log} b={b} a={}", count(&a))
        }
        // the log is left behind, but everything in it is in the database
        "wal_renamed_checkpointed_log_left" => {
            make_wal(db)?;
            let (a, r) = (open(db)?, open_read_only(db)?);
            let first = insert(&a);
            let log = get(&a, "PRAGMA wal_checkpoint(FULL)");
            let read = count(&r);
            drop(a);
            drop(r);
            let left = names(dir);
            io("rename", fs::rename(db, second));
            let _ = fs::remove_file(format!("{db}-shm"));
            let b = read_write(open(second));
            format!("a={first} busy={log} r={read} {left} b={b}")
        }
        "wal_renamed_with_its_log" => {
            let w = make_crashed_wal(dir, "c")?;
            let first = count(&open_read_only(&w)?);
            io("rename", fs::rename(&w, second));
            let wal = format!("{second}-wal");
            io("rename", fs::rename(format!("{w}-wal"), wal));
            let _ = fs::remove_file(format!("{w}-shm"));
            format!("{first} b={}", read_write(open(second)))
        }
        // copies of a directory made with hard links, both read at a time
        "wal_two_hard_linked_snapshots" => {
            make_wal(db)?;
            let (one, two) = (format!("{dir}/1"), format!("{dir}/2"));
            mkdir(&one);
            mkdir(&two);
            let (one, two) = (format!("{one}/x.db"), format!("{two}/x.db"));
            io("link", fs::hard_link(db, &one));
            io("link", fs::hard_link(db, &two));
            let a = open_read_only(&one)?;
            let first = count(&a);
            let b = open_and(open_read_only(&two), count);
            format!("1={first} 2={b} 1={}", count(&a))
        }
        "wal_two_hard_linked_snapshots_immutable" => {
            make_wal(db)?;
            io("link", fs::hard_link(db, second));
            let a = open_uri(db, "immutable=1")?;
            let first = count(&a);
            let b = open_and(open_uri(second, "immutable=1"), count);
            format!("1={first} 2={b} {}", names(dir))
        }

        // ---- the VFS unix-excl by name: SQLite keeps the WAL index in memory
        "vfs_unix_excl_wal_files" => {
            let c = open_vfs(db, "unix-excl")?;
            let mode = get(&c, "PRAGMA journal_mode=WAL");
            let made = sql(&c, "CREATE TABLE t(x); INSERT INTO t VALUES (1)");
            let other = open_and(open_vfs(db, "unix-excl"), count);
            format!("{mode} {made} other={other} {}", sizes(dir))
        }
        "vfs_unix_excl_wal_directory_not_writable" => {
            let w = make_crashed_wal(dir, "c")?;
            deny_writing_dir(&format!("{dir}/c"));
            open_and(open_vfs(&w, "unix-excl"), |c| {
                format!("{} {}", count(c), insert(c))
            })
        }
        "vfs_unknown" => {
            let by_name = open_and(open_vfs(db, "unix-none-such"), count);
            let uri = open_and(open_uri(db, "vfs=none-such"), count);
            let c = open(":memory:")?;
            let s = format!("ATTACH 'file:{db}?vfs=none-such' AS x");
            format!("{by_name} {uri} {} {}", sql(&c, &s), names(dir))
        }
        // without shared memory WAL needs locking_mode=EXCLUSIVE
        "vfs_dotfile_and_none_wal" => {
            let mut out = Vec::new();
            for vfs in ["unix-dotfile", "unix-none"] {
                let p = format!("{dir}/{vfs}.db");
                let c = open_vfs(&p, vfs)?;
                let plain = get(&c, "PRAGMA journal_mode=WAL");
                let lock = get(&c, "PRAGMA locking_mode=EXCLUSIVE");
                let wal = get(&c, "PRAGMA journal_mode=WAL");
                let made = sql(&c, "CREATE TABLE t(x); INSERT INTO t VALUES (1)");
                let other = open_and(open_vfs(&p, vfs), count);
                let normal = get(&c, "PRAGMA locking_mode=NORMAL");
                let read = count(&c);
                out.push(format!(
                    "{plain},{lock},{wal},{made},other={other},{normal},{read}"
                ));
                out.push(names(dir));
                drop(c);
                out.push(open_and(open_vfs(&p, vfs), count));
            }
            out.join(" ")
        }
        "vfs_dotfile_two_engines" => {
            make(db)?;
            let a = open_vfs(db, "unix-dotfile")?;
            let m = attached(&format!("file:{db}?vfs=unix-dotfile"))?;
            a.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (3)")?;
            let read = get(&m, "SELECT count(*) FROM x.t");
            let during = names(dir);
            let commit = sql(&a, "COMMIT");
            let write = sql(&m, "INSERT INTO x.t VALUES (4)");
            format!(
                "{read} {during} {commit} {write} {} {}",
                count(&a),
                names(dir)
            )
        }
        "vfs_dotfile_lock_left_by_a_crash" => {
            make_big(db)?;
            let said = child(&format!("crash:{SPILL}"), db, "unix-dotfile");
            let left = names(dir);
            let locked = open_and(open_vfs(db, "unix-dotfile"), |c| get(c, BIG));
            let _ = fs::remove_dir(format!("{db}.lock"));
            let _ = fs::remove_file(format!("{db}.lock"));
            let free = open_and(open_vfs(db, "unix-dotfile"), |c| {
                format!("{},{}", get(c, BIG), check(c))
            });
            format!("{said} {left} {locked} {free} {}", names(dir))
        }

        // ---- fork while the connection of the parent is idle. The child
        // opens the file anew; it is another process, so the parent's lock
        // must keep it out.
        "fork_child_opens_anew" => {
            make(db)?;
            let a = open(db)?;
            let first = count(&a);
            let (go, said) = (format!("{dir}/go"), format!("{dir}/said"));
            let pid = unsafe { fork() };
            if pid < 0 {
                return Ok("fork failed".to_string());
            }
            if pid == 0 {
                for _ in 0..1000 {
                    if exists(&go) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                let r = open_and(open(db), |c| {
                    sql(c, "BEGIN IMMEDIATE; INSERT INTO t VALUES (3); COMMIT")
                });
                let _ = fs::write(&said, r);
                unsafe { _exit(0) }
            }
            let begin = sql(&a, "BEGIN IMMEDIATE; INSERT INTO t VALUES (4)");
            io("write", fs::write(&go, ""));
            let mut status = 0;
            if unsafe { waitpid(pid, &mut status, 0) } != pid {
                broken("waitpid");
            }
            let child = fs::read_to_string(&said).unwrap_or_default();
            let commit = sql(&a, "COMMIT");
            format!(
                "a={first} begin={begin} child={child},{status} commit={commit} {} {}",
                count(&a),
                check(&a)
            )
        }

        // ---- temporary files
        "temp_store_directory_of_other_connection" => {
            let t = format!("{dir}/tmp");
            mkdir(&t);
            let (a, b) = (open(db)?, open(second)?);
            let set = sql(&a, &format!("PRAGMA temp_store_directory='{t}'"));
            let mut out = vec![set, get(&a, "PRAGMA temp_store_directory")];
            out.push(get(&b, "PRAGMA temp_store_directory"));
            let c = open(":memory:")?;
            out.push(get(&c, "PRAGMA temp_store_directory"));
            let filled = sql(&b, TEMP_FILE);
            out.push(format!("{filled},{}", temp_directories()));
            out.join(" ")
        }
        "temp_store_directory_missing" => {
            let a = open(db)?;
            let set = sql(&a, &format!("PRAGMA temp_store_directory='{dir}/none'"));
            format!("{set} {}", get(&a, "PRAGMA temp_store_directory"))
        }
        "temp_file_in_sqlite_tmpdir" => {
            let t = format!("{dir}/tmp");
            mkdir(&t);
            std::env::set_var("SQLITE_TMPDIR", &t);
            let a = open(db)?;
            let filled = sql(&a, TEMP_FILE);
            let read = get(&a, "SELECT count(*) FROM big");
            format!("{filled} {read} {} {}", temp_directories(), names(&t))
        }
        "temp_file_next_directory_when_one_is_gone" => {
            let (s, t) = (format!("{dir}/none"), format!("{dir}/tmp"));
            mkdir(&t);
            std::env::set_var("SQLITE_TMPDIR", &s);
            std::env::set_var("TMPDIR", &t);
            let a = open(db)?;
            format!("{} {}", sql(&a, TEMP_FILE), temp_directories())
        }
        // (SQLite asks for the variables once in a process)
        "temp_directory_set_after_first_connection" => {
            let (one, two) = (format!("{dir}/1"), format!("{dir}/2"));
            mkdir(&one);
            mkdir(&two);
            std::env::set_var("SQLITE_TMPDIR", &one);
            let a = open(db)?;
            let filled = sql(&a, TEMP_FILE);
            std::env::set_var("SQLITE_TMPDIR", &two);
            let b = open(second)?;
            format!("{filled} {} {}", sql(&b, TEMP_FILE), temp_directories())
        }
        // a database without a name is a temporary file too
        "database_without_a_name" => {
            let c = open("")?;
            let made = sql(
                &c,
                "PRAGMA cache_size=5; CREATE TABLE t(x);
                 WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2000)
                 INSERT INTO t SELECT printf('%0500d', i) FROM n;",
            );
            let wal = get(&c, "PRAGMA journal_mode=WAL");
            let other = open_and(open(""), count);
            format!("{made} {wal} {} {} other={other}", count(&c), check(&c))
        }

        // ---- super-journals of transactions over two files
        "super_journal_there" | "super_journal_there_attached" => {
            let (one, two) = (make_hot(dir, "1")?, make_hot(dir, "2")?);
            let name = format!("{dir}/s-mj0123456789");
            let (j1, j2) = (format!("{one}-journal"), format!("{two}-journal"));
            io("write", fs::write(&name, format!("{j1}\0{j2}\0")));
            name_super_journal(&j1, &name);
            name_super_journal(&j2, &name);
            let mut out = Vec::new();
            if case == "super_journal_there" {
                for p in [&one, &two] {
                    let r = open_and(open(p), |c| format!("{},{}", get(c, BIG), check(c)));
                    out.push(format!("{r} super={}", exists(&name)));
                }
            } else {
                let c = open(":memory:")?;
                for (p, n) in [(&one, "x"), (&two, "y")] {
                    c.execute(&format!("ATTACH ?1 AS {n}"), [p.as_str()])?;
                }
                for n in ["y", "x"] {
                    let r = get(&c, &format!("SELECT count(*) || '/' || sum(x) FROM {n}.t"));
                    out.push(format!("{r} super={}", exists(&name)));
                }
            }
            format!("{} {}{}", out.join(" "), exists(&j1), exists(&j2))
        }
        // then the transaction was committed: the journal is only removed
        "super_journal_gone" => {
            let p = make_hot(dir, "1")?;
            let journal = format!("{p}-journal");
            name_super_journal(&journal, &format!("{dir}/s-mj0123456789"));
            let c = open(&p)?;
            let undone = get(&c, "SELECT sum(x)=count(*) FROM t");
            format!("undone={undone} journal={}", exists(&journal))
        }
        "super_journal_name_damaged" => {
            let p = make_hot(dir, "1")?;
            let journal = format!("{p}-journal");
            name_super_journal(&journal, &format!("{dir}/s-mj0123456789"));
            let mut b = io("read", fs::read(&journal));
            let at = b.len() - 20;
            b[at] ^= 1;
            io("write", fs::write(&journal, b));
            let c = open(&p)?;
            format!("{} {}", get(&c, BIG), exists(&journal))
        }
        "two_files_commit_refused_by_reader" => {
            make(db)?;
            make(second)?;
            let a = open(db)?;
            a.execute("ATTACH ?1 AS y", [second])?;
            let r = open(second)?;
            r.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            let write = sql(
                &a,
                "BEGIN; INSERT INTO main.t VALUES (3); INSERT INTO y.t VALUES (3)",
            );
            let refused = sql(&a, "COMMIT");
            let during = names(dir);
            let end = sql(&r, "COMMIT");
            let commit = sql(&a, "COMMIT");
            format!(
                "{write} {refused} {during} {end} {commit} {} {},{}",
                names(dir),
                count(&a),
                count(&r)
            )
        }
        "two_files_commit_journal_modes" => {
            let mut out = Vec::new();
            let modes = ["DELETE", "TRUNCATE", "PERSIST", "MEMORY", "OFF", "WAL"];
            for (i, m) in modes.iter().enumerate() {
                for (k, n) in modes.iter().enumerate() {
                    let d = format!("{dir}/{i}{k}");
                    mkdir(&d);
                    let c = open(&format!("{d}/a.db"))?;
                    c.execute("ATTACH ?1 AS y", [format!("{d}/b.db")])?;
                    c.execute_batch("CREATE TABLE main.t(x); CREATE TABLE y.t(x)")?;
                    get(&c, &format!("PRAGMA main.journal_mode={m}"));
                    get(&c, &format!("PRAGMA y.journal_mode={n}"));
                    let r = sql(
                        &c,
                        "BEGIN; INSERT INTO main.t VALUES (1); INSERT INTO y.t VALUES (1); COMMIT",
                    );
                    out.push(format!("{m}/{n}:{r},{}", sizes(&d)));
                }
            }
            out.join(" ")
        }

        // ---- a process that dies, and what the next one finds
        "crash_in_transaction" => {
            let mut out = Vec::new();
            for m in ["DELETE", "TRUNCATE", "PERSIST"] {
                for lock in ["NORMAL", "EXCLUSIVE"] {
                    let d = format!("{dir}/{m}{lock}");
                    mkdir(&d);
                    let p = format!("{d}/a.db");
                    make_big(&p)?;
                    let s = format!(
                        "PRAGMA locking_mode={lock}; PRAGMA journal_mode={m};
                         INSERT INTO t VALUES (1, 'kept'); {SPILL}"
                    );
                    out.push(format!("{m},{lock}:{}", crash(&p, &d, &s, None, "-")));
                }
            }
            out.join(" ")
        }
        "crash_after_commit" => {
            let mut out = Vec::new();
            for m in ["PERSIST", "TRUNCATE", "WAL"] {
                for lock in ["NORMAL", "EXCLUSIVE"] {
                    let d = format!("{dir}/{m}{lock}");
                    mkdir(&d);
                    let p = format!("{d}/a.db");
                    make_big(&p)?;
                    let s = format!(
                        "PRAGMA locking_mode={lock}; PRAGMA journal_mode={m};
                         {SPILL} COMMIT; INSERT INTO t VALUES (1, 'kept');"
                    );
                    out.push(format!("{m},{lock}:{}", crash(&p, &d, &s, None, "-")));
                }
            }
            out.join(" ")
        }
        "crash_wal_in_transaction" => {
            let mut out = Vec::new();
            for lock in ["NORMAL", "EXCLUSIVE"] {
                let d = format!("{dir}/{lock}");
                mkdir(&d);
                let p = format!("{d}/a.db");
                make_big(&p)?;
                let s = format!(
                    "PRAGMA locking_mode={lock}; PRAGMA journal_mode=WAL;
                     INSERT INTO t VALUES (1, 'kept'); {SPILL}"
                );
                out.push(format!("{lock}:{}", crash(&p, &d, &s, None, "-")));
            }
            out.join(" ")
        }
        // the survivor has the file open (VFS unix on both)
        "crash_beside_open_connection" => {
            let mut out = Vec::new();
            for m in ["DELETE", "PERSIST", "WAL"] {
                let d = format!("{dir}/{m}");
                mkdir(&d);
                let p = format!("{d}/a.db");
                make_big(&p)?;
                let a = open_vfs(&p, "unix")?;
                let mode = get(&a, &format!("PRAGMA journal_mode={m}"));
                let first = get(&a, BIG);
                let r = crash(&p, &d, SPILL, Some(&a), "unix");
                out.push(format!("{mode}:{first} {r}"));
            }
            out.join(" ")
        }
        // a connection that may only read does not keep others out, and
        // cannot undo what they leave
        "crash_beside_read_only_connection" => {
            make_big(db)?;
            let a = open_read_only(db)?;
            let first = get(&a, BIG);
            let said = child(&format!("crash:{SPILL}"), db, "-");
            let hot = get(&a, BIG);
            let b = open_and(open(db), |c| get(c, BIG));
            format!("a={first} child={said} a={hot} b={b} a={}", get(&a, BIG))
        }

        // ---- which files there are, and how large
        "files_after_each_journal_mode" => {
            let c = open(db)?;
            c.execute_batch("CREATE TABLE t(x)")?;
            let mut out = Vec::new();
            for m in [
                "DELETE", "PERSIST", "TRUNCATE", "PERSIST", "MEMORY", "OFF", "WAL", "PERSIST",
                "WAL", "DELETE", "TRUNCATE", "OFF", "DELETE",
            ] {
                let mode = get(&c, &format!("PRAGMA journal_mode={m}"));
                let r = insert(&c);
                out.push(format!("{mode},{r},{}", sizes(dir)));
            }
            drop(c);
            format!("{} closed:{}", out.join(" "), sizes(dir))
        }
        "files_locking_mode_exclusive" => {
            let mut out = Vec::new();
            for m in JOURNAL_MODES {
                let d = format!("{dir}/{m}");
                mkdir(&d);
                let p = format!("{d}/a.db");
                make(&p)?;
                let c = open(&p)?;
                get(&c, &format!("PRAGMA journal_mode={m}"));
                get(&c, "PRAGMA locking_mode=EXCLUSIVE");
                let one = insert(&c);
                let held = sizes(&d);
                let others = [
                    open_and(open(&p), count),
                    open_and(attached(&p), |c| get(c, "SELECT count(*) FROM x.t")),
                    child("read", &p, "-"),
                ];
                get(&c, "PRAGMA locking_mode=NORMAL");
                let still = open_and(open(&p), count);
                let two = insert(&c);
                let free = open_and(open(&p), count);
                out.push(format!(
                    "{m}:{one},{held},{},{still},{two},{free},{}",
                    others.join(","),
                    sizes(&d)
                ));
            }
            out.join(" ")
        }
        // WAL entered with the exclusive mode on has no -shm file
        "files_wal_locking_mode_exclusive" => {
            make(db)?;
            let c = open(db)?;
            let mut out = vec![get(&c, "PRAGMA locking_mode=EXCLUSIVE")];
            out.push(get(&c, "PRAGMA journal_mode=WAL"));
            out.push(insert(&c));
            out.push(sizes(dir));
            out.push(open_and(open(db), count));
            out.push(open_and(attached(db), |c| {
                get(c, "SELECT count(*) FROM x.t")
            }));
            out.push(child("read", db, "-"));
            out.push(get(&c, "PRAGMA locking_mode=NORMAL"));
            out.push(count(&c));
            out.push(sizes(dir));
            out.push(open_and(open(db), count));
            out.push(insert(&c));
            drop(c);
            out.push(sizes(dir));
            out.join(" ")
        }
        "files_wal_then_locking_mode_exclusive" => {
            make_wal(db)?;
            let c = open(db)?;
            let mut out = vec![insert(&c), get(&c, "PRAGMA locking_mode=EXCLUSIVE")];
            out.push(insert(&c));
            out.push(open_and(open(db), count));
            out.push(open_and(attached(db), |c| {
                get(c, "SELECT count(*) FROM x.t")
            }));
            out.push(get(&c, "PRAGMA locking_mode=NORMAL"));
            out.push(insert(&c));
            out.push(open_and(open(db), count));
            out.push(sizes(dir));
            out.join(" ")
        }
        "files_journal_size_limit" => {
            let mut out = Vec::new();
            for (m, limit) in [
                ("PERSIST", -1),
                ("PERSIST", 0),
                ("PERSIST", 3000),
                ("WAL", 0),
                ("WAL", 5000),
            ] {
                let d = format!("{dir}/{m}{limit}");
                mkdir(&d);
                let p = format!("{d}/a.db");
                make_big(&p)?;
                let c = open(&p)?;
                get(&c, &format!("PRAGMA journal_mode={m}"));
                let l = get(&c, &format!("PRAGMA journal_size_limit={limit}"));
                let big = sql(&c, "UPDATE t SET x=2");
                let mut seen = vec![sizes(&d)];
                get(&c, "PRAGMA wal_checkpoint(RESTART)");
                let small = sql(&c, "UPDATE t SET x=3 WHERE rowid=1");
                seen.push(sizes(&d));
                drop(c);
                seen.push(sizes(&d));
                out.push(format!("{m},{l},{big},{small},{}", seen.join(",")));
            }
            out.join(" ")
        }
        "files_persistent_wal" => {
            let mut out = Vec::new();
            for (n, limit) in [("a", "-1"), ("b", "0")] {
                let d = format!("{dir}/{n}");
                mkdir(&d);
                let p = format!("{d}/a.db");
                make_wal(&p)?;
                let c = open(&p)?;
                let before = control!(c, PersistWal, -1);
                let set = control!(c, PersistWal, 1);
                let after = control!(c, PersistWal, -1);
                get(&c, &format!("PRAGMA journal_size_limit={limit}"));
                let r = insert(&c);
                drop(c);
                let left = sizes(&d);
                let again = read_write(open(&p));
                out.push(format!(
                    "{before},{set},{after},{r},{left},{again},{}",
                    sizes(&d)
                ));
            }
            out.join(" ")
        }
        "files_chunk_size" => {
            make_big(db)?;
            let c = open(db)?;
            let mut out = vec![size(db).to_string(), control!(c, ChunkSize, 65536)];
            for s in [
                "INSERT INTO t VALUES (1, 'x')",
                "INSERT INTO t SELECT x, p FROM t",
                "DELETE FROM t WHERE rowid>10",
                "VACUUM",
            ] {
                out.push(format!("{},{}", sql(&c, s), size(db)));
            }
            out.push(control!(c, ChunkSize, 0));
            out.push(sql(&c, "INSERT INTO t VALUES (1, 'x')"));
            out.push(sql(&c, "VACUUM"));
            out.push(size(db).to_string());
            out.push(check(&c));
            drop(c);
            format!("{} closed:{}", out.join(" "), size(db))
        }
        "files_size_hint" => {
            make_big(db)?;
            let c = open(db)?;
            let mut out = vec![size(db).to_string()];
            for (chunk, hint) in [(0, 1_000_000i64), (65536, 1_000_000), (65536, 1), (0, -5)] {
                out.push(control!(c, ChunkSize, chunk));
                out.push(sql(&c, "BEGIN IMMEDIATE; UPDATE t SET x=2 WHERE rowid=1"));
                out.push(control!(c, SizeHint, hint));
                out.push(size(db).to_string());
                out.push(sql(&c, "COMMIT"));
                out.push(size(db).to_string());
            }
            format!("{} {} {}", out.join(","), get(&c, BIG), check(&c))
        }
        "files_powersafe_overwrite" => {
            let mut out = Vec::new();
            for p in ["", "psow=0", "psow=1", "psow=no"] {
                let d = format!("{dir}/{}", p.replace('=', "_") + "d");
                mkdir(&d);
                let c = open_uri(&format!("{d}/a.db"), p)?;
                let asked = control!(c, PowerSafeOverwrite, -1);
                get(&c, "PRAGMA journal_mode=WAL");
                let made = sql(&c, "CREATE TABLE t(x); INSERT INTO t VALUES (1)");
                let wal = sizes(&d);
                get(&c, "PRAGMA journal_mode=PERSIST");
                let r = insert(&c);
                out.push(format!("{asked},{made},{wal},{r},{}", sizes(&d)));
            }
            out.join(" ")
        }

        // ---- the file was moved, removed, written over
        "moved_as_the_engine_sees_it" => {
            make(db)?;
            let c = open(db)?;
            count(&c);
            let mut out = vec![control!(c, HasMoved, -1)];
            io("rename", fs::rename(db, second));
            out.push(control!(c, HasMoved, -1));
            io("rename", fs::rename(second, db));
            out.push(control!(c, HasMoved, -1));
            io("link", fs::hard_link(db, second));
            io("remove", fs::remove_file(db));
            out.push(control!(c, HasMoved, -1));
            copy(second, db);
            out.push(control!(c, HasMoved, -1));
            out.push(insert(&c));
            io("remove", fs::remove_file(db));
            io("symlink", symlink("b.db", db));
            out.push(control!(c, HasMoved, -1));
            out.push(insert(&c));
            out.join(" ")
        }
        "directory_renamed" => {
            let (one, two) = (format!("{dir}/1"), format!("{dir}/2"));
            mkdir(&one);
            let p = format!("{one}/a.db");
            make(&p)?;
            let c = open(&p)?;
            let first = insert(&c);
            io("rename", fs::rename(&one, &two));
            let gone = format!("{},{}", count(&c), insert(&c));
            mkdir(&one);
            let empty = format!("{},{},{}", count(&c), insert(&c), names(&one));
            let _ = fs::remove_dir_all(&one);
            io("rename", fs::rename(&two, &one));
            format!("{first} {gone} {empty} {},{}", insert(&c), count(&c))
        }
        "written_over_while_open" => {
            make(db)?;
            make(second)?;
            for _ in 0..5 {
                insert(&open(second)?);
            }
            let c = open(db)?;
            let first = count(&c);
            let new = io("read", fs::read(second));
            io("write", fs::write(db, new));
            let read = count(&c);
            let wrote = insert(&c);
            format!("{first} {read} {wrote} {}", open_and(open(db), count))
        }
        "journal_removed_in_transaction" => {
            let mut out = Vec::new();
            for end in ["COMMIT", "ROLLBACK"] {
                for m in JOURNAL_MODES {
                    let d = format!("{dir}/{end}{m}");
                    mkdir(&d);
                    let p = format!("{d}/a.db");
                    make_big(&p)?;
                    let c = open(&p)?;
                    get(&c, &format!("PRAGMA journal_mode={m}"));
                    let begin = sql(&c, SPILL);
                    let _ = fs::remove_file(format!("{p}-journal"));
                    let r = sql(&c, end);
                    out.push(format!(
                        "{end},{m}:{begin},{r},{},{},{}",
                        get(&c, BIG),
                        check(&c),
                        names(&d)
                    ));
                }
            }
            out.join(" ")
        }
        "wal_files_removed_while_open" => {
            let mut out = Vec::new();
            for f in ["-wal", "-shm"] {
                let d = format!("{dir}/{f}");
                mkdir(&d);
                let p = format!("{d}/a.db");
                make_wal(&p)?;
                let c = open(&p)?;
                let first = insert(&c);
                io("remove", fs::remove_file(format!("{p}{f}")));
                let then = format!("{},{}", insert(&c), count(&c));
                drop(c);
                let left = names(&d);
                out.push(format!("{first},{then},{left},{}", read_write(open(&p))));
            }
            out.join(" ")
        }

        // ---- rights
        "journal_cannot_be_removed" => {
            let mut out = Vec::new();
            for m in ["DELETE", "TRUNCATE", "PERSIST"] {
                let d = format!("{dir}/{m}");
                mkdir(&d);
                let p = format!("{d}/a.db");
                make(&p)?;
                let c = open(&p)?;
                get(&c, &format!("PRAGMA journal_mode={m}"));
                let begin = sql(&c, "BEGIN; INSERT INTO t VALUES (3)");
                deny_writing_dir(&d);
                let commit = sql(&c, "COMMIT");
                let read = count(&c);
                let end = sql(&c, "ROLLBACK");
                chmod(&d, 0o755);
                let left = names(&d);
                let after = format!("{},{}", count(&c), insert(&c));
                drop(c);
                out.push(format!(
                    "{m}:{begin},{commit},{read},{end},{left},{after},{}",
                    open_and(open(&p), count)
                ));
            }
            out.join(" ")
        }
        "directory_not_readable" => {
            let mut out = Vec::new();
            for level in ["FULL", "EXTRA"] {
                for m in ["DELETE", "PERSIST", "WAL"] {
                    let d = format!("{dir}/{level}{m}");
                    mkdir(&d);
                    let p = format!("{d}/a.db");
                    make(&p)?;
                    chmod(&d, 0o333);
                    if fs::read_dir(&d).is_ok() {
                        broken("this user may read a directory of mode 0333 (root?)");
                    }
                    let r = open_and(open(&p), |c| {
                        let level = sql(c, &format!("PRAGMA synchronous={level}"));
                        let mode = get(c, &format!("PRAGMA journal_mode={m}"));
                        format!("{level},{mode},{},{}", insert(c), count(c))
                    });
                    chmod(&d, 0o755);
                    out.push(format!("{r},{}", names(&d)));
                }
            }
            out.join(" ")
        }
        "hot_journal_not_readable_or_not_writable" => {
            let mut out = Vec::new();
            for (sub, mode) in [("1", 0o000), ("2", 0o444), ("3", 0o222)] {
                let p = make_hot(dir, sub)?;
                let journal = format!("{p}-journal");
                chmod(&journal, mode);
                let c = open(&p)?;
                let first = get(&c, BIG);
                let wrote = sql(&c, "INSERT INTO t VALUES (0, 'new')");
                let left = exists(&journal);
                if left {
                    chmod(&journal, 0o644);
                }
                out.push(format!("{mode:o}:{first},{wrote},{left},{}", get(&c, BIG)));
            }
            out.join(" ")
        }
        "wal_not_readable_or_not_writable" => {
            let mut out = Vec::new();
            for (sub, mode) in [("1", 0o000), ("2", 0o444), ("3", 0o222)] {
                let p = make_crashed_wal(dir, sub)?;
                let wal = format!("{p}-wal");
                chmod(&wal, mode);
                let c = open(&p)?;
                let r = format!("{},{}", count(&c), insert(&c));
                drop(c);
                if exists(&wal) {
                    chmod(&wal, 0o644);
                }
                out.push(format!(
                    "{mode:o}:{r},{},{}",
                    names(&format!("{dir}/{sub}")),
                    read_write(open(&p))
                ));
            }
            out.join(" ")
        }
        // the files beside a database get its mode, whatever the umask is
        "modes_of_new_files" => {
            let mut out = Vec::new();
            for mask in [0o022, 0o077, 0o000] {
                unsafe { umask(0o022) };
                for mode in [0o600, 0o640, 0o664, 0o666] {
                    let d = format!("{dir}/{mask:o}-{mode:o}");
                    mkdir(&d);
                    let p = format!("{d}/a.db");
                    make(&p)?;
                    chmod(&p, mode);
                    unsafe { umask(mask) };
                    let c = open(&p)?;
                    get(&c, "PRAGMA journal_mode=PERSIST");
                    insert(&c);
                    let one = modes(&d);
                    get(&c, "PRAGMA journal_mode=WAL");
                    insert(&c);
                    out.push(format!("{mask:o}:{one},{}", modes(&d)));
                    drop(c);
                    unsafe { umask(0o022) };
                }
            }
            out.join(" ")
        }
        "modes_of_new_database" => {
            let mut out = Vec::new();
            make(second)?;
            chmod(second, 0o660);
            for mask in [0o022, 0o077, 0o000, 0o027] {
                unsafe { umask(mask) };
                let plain = format!("{dir}/new{mask:o}.db");
                let like = format!("{dir}/like{mask:o}.db");
                let one = read_write(open(&plain));
                let two = read_write(open_uri(&like, &format!("modeof={second}")));
                out.push(format!("{one};{two}"));
            }
            unsafe { umask(0o022) };
            let none = open_and(open_uri(db, &format!("modeof={dir}/none")), count);
            format!("{} {none} {}", out.join(" "), modes(dir))
        }

        // ---- names of the side files that are something else
        "side_files_are_symlinks" => {
            let mut out = Vec::new();
            for (n, f) in [("1", "-journal"), ("2", "-wal"), ("3", "-shm")] {
                let d = format!("{dir}/{n}");
                mkdir(&d);
                let p = format!("{d}/a.db");
                if n == "1" {
                    make(&p)?;
                } else {
                    make_wal(&p)?;
                }
                let target = format!("{d}/target");
                io("write", fs::write(&target, ""));
                io("symlink", symlink("target", format!("{p}{f}")));
                out.push(format!("{f}:{},{}", read_write(open(&p)), sizes(&d)));
            }
            out.join(" ")
        }
        "side_files_are_directories" => {
            let mut out = Vec::new();
            for (n, f) in [("1", "-journal"), ("2", "-wal"), ("3", "-shm")] {
                let d = format!("{dir}/{n}");
                mkdir(&d);
                let p = format!("{d}/a.db");
                if n == "1" {
                    make(&p)?;
                } else {
                    make_wal(&p)?;
                }
                mkdir(&format!("{p}{f}"));
                out.push(format!("{f}:{},{}", read_write(open(&p)), names(&d)));
            }
            out.join(" ")
        }

        // ---- files that are none
        "special_files" => {
            let fifo = format!("{dir}/fifo");
            let name = CString::new(fifo.as_str()).unwrap_or_default();
            if unsafe { mkfifo(name.as_ptr(), 0o644) } != 0 {
                broken("mkfifo");
            }
            let socket = format!("{dir}/socket");
            let _held = io("bind", std::os::unix::net::UnixListener::bind(&socket));
            let mut out = Vec::new();
            for p in ["/dev/null", "/dev/full", fifo.as_str(), socket.as_str()] {
                let r = open_and(open(p), |c| {
                    let mode = get(c, "PRAGMA journal_mode=MEMORY");
                    let read = get(c, "SELECT count(*) FROM sqlite_schema");
                    let write = sql(c, "CREATE TABLE t(x)");
                    let after = get(c, "SELECT count(*) FROM sqlite_schema");
                    format!("{mode},{read},{write},{after}")
                });
                out.push(format!("{}:{r}", p.rsplit('/').next().unwrap_or(p)));
            }
            let proc = open_and(open_read_only("/proc/version"), |c| {
                get(c, "SELECT count(*) FROM sqlite_schema")
            });
            format!("{} proc:{proc}", out.join(" "))
        }
        "odd_sizes" => {
            let mut out = Vec::new();
            let p = format!("{dir}/x.db");
            make_big(&p)?;
            let whole = io("read", fs::read(&p));
            let n = whole.len();
            for len in [
                0,
                1,
                99,
                100,
                511,
                512,
                1024,
                n - 1024,
                n - 1,
                n + 1,
                n + 100_000,
            ] {
                let mut b = whole.clone();
                b.resize(len, 0);
                io("write", fs::write(&p, b));
                let r = open_and(open(&p), |c| {
                    format!(
                        "{},{}",
                        get(c, "SELECT count(*) FROM sqlite_schema"),
                        sql(c, "CREATE TABLE u(x)")
                    )
                });
                out.push(format!("{r},{}", size(&p)));
            }
            out.join(" ")
        }
        // part.sh: ulimit -f, and SIGXFSZ ignored
        "file_size_limit" => {
            let mut out = Vec::new();
            for m in ["DELETE", "PERSIST", "WAL"] {
                let d = format!("{dir}/{m}");
                mkdir(&d);
                let p = format!("{d}/a.db");
                make(&p)?;
                let c = open(&p)?;
                get(&c, &format!("PRAGMA journal_mode={m}"));
                let mut done = 0;
                let mut last = String::new();
                for _ in 0..400 {
                    last = sql(&c, "INSERT INTO t VALUES (zeroblob(5000))");
                    if last != "ok" {
                        break;
                    }
                    done += 1;
                }
                let checkpoint = get(&c, "PRAGMA wal_checkpoint(TRUNCATE)");
                let after = format!("{},{}", count(&c), check(&c));
                let small = sql(&c, "DELETE FROM t WHERE rowid>10");
                let vacuum = sql(&c, "VACUUM");
                drop(c);
                out.push(format!(
                    "{m}:{done},{last},{checkpoint},{after},{small},{vacuum},{}",
                    read_write(open(&p))
                ));
            }
            out.join(" ")
        }

        // ---- nolock and immutable beside a writer
        "nolock_beside_writer" => {
            make(db)?;
            let uri = format!("file:{db}?nolock=1");
            let a = open(db)?;
            a.execute_batch("BEGIN EXCLUSIVE; INSERT INTO t VALUES (3)")?;
            let same = open_and(open(&uri), count);
            let engine = open_and(attached(&uri), |c| get(c, "SELECT count(*) FROM x.t"));
            let process = child("read", &uri, "-");
            let commit = sql(&a, "COMMIT");
            let after = open_and(open(&uri), count);
            format!("{same} {engine} {process} {commit} {after}")
        }
        "nolock_wal" => {
            make_wal(db)?;
            let r = open_and(open_uri(db, "nolock=1"), |c| {
                format!("{} {}", count(c), insert(c))
            });
            let new = open_and(open_uri(second, "nolock=1"), |c| {
                let mode = get(c, "PRAGMA journal_mode=WAL");
                format!("{mode} {}", sql(c, "CREATE TABLE t(x)"))
            });
            format!("{r} {new} {}", names(dir))
        }
        "immutable_beside_writer" => {
            make(db)?;
            let uri = format!("file:{db}?immutable=1");
            let i = open(&uri)?;
            let first = count(&i);
            let a = open(db)?;
            let wrote = insert(&a);
            let old = count(&i);
            let process = child("read", &uri, "-");
            let write = insert(&i);
            a.execute_batch("BEGIN EXCLUSIVE; INSERT INTO t VALUES (3)")?;
            let during = open_and(open(&uri), count);
            drop(i);
            let other = child("insert", db, "-");
            format!(
                "{first} {wrote} {old} {process} {write} {during} {other} {}",
                sql(&a, "COMMIT")
            )
        }

        // ---- how a file is named
        "relative_name_and_changed_directory" => {
            let (one, two) = (format!("{dir}/1"), format!("{dir}/2"));
            mkdir(&one);
            mkdir(&two);
            io("chdir", std::env::set_current_dir(&one));
            let a = open("a.db")?;
            let made = sql(&a, "CREATE TABLE t(x)");
            let path = a.path().unwrap_or("none").to_string();
            io("chdir", std::env::set_current_dir(&two));
            let wrote = insert(&a);
            let b = open_and(open("a.db"), count);
            let c = open_and(open("../1/./a.db"), |c| {
                format!("{},{}", c.path().unwrap_or("none"), read_write(open(&path)))
            });
            let at = sql(&a, "ATTACH 'x.db' AS x; CREATE TABLE x.t(x)");
            format!(
                "{made} {path} {wrote} {b} {c} {at} {} {}",
                names(&one),
                names(&two)
            )
        }
        "current_directory_removed" => {
            let d = format!("{dir}/d");
            mkdir(&d);
            io("chdir", std::env::set_current_dir(&d));
            io("rmdir", fs::remove_dir(&d));
            let new = |r| open_and(r, |c| sql(c, "CREATE TABLE t(x)"));
            format!(
                "{} {} {}",
                new(open("a.db")),
                new(open(":memory:")),
                new(open(db))
            )
        }
        "name_in_proc_self_fd" => {
            make(db)?;
            let f = io("open", fs::File::open(db));
            let n = std::os::fd::AsRawFd::as_raw_fd(&f);
            let p = format!("/proc/self/fd/{n}");
            let see = |r: Result<Connection>| {
                open_and(r, |c| {
                    let path = c.path().unwrap_or("none").to_string();
                    format!("{path},{}", read_write(open(&path)))
                })
            };
            let there = see(open(&p));
            io("remove", fs::remove_file(db));
            let gone = open_and(open(&p), |c| {
                format!("{},{}", c.path().unwrap_or("none"), count(c))
            });
            format!("{there} {gone} {}", names(dir))
        }
        "path_of_the_connection" => {
            make(db)?;
            io("symlink", symlink("a.db", second));
            let mut out = Vec::new();
            for p in [
                db.to_string(),
                second.to_string(),
                format!("{dir}//./a.db"),
                format!("{dir}/../{}/a.db", dir.rsplit('/').next().unwrap_or("")),
                format!("file:{db}?mode=ro"),
                format!("file:{second}#x"),
                format!("file://localhost{db}"),
                format!("file://{db}"),
                format!("file://elsewhere{db}"),
                String::new(),
                ":memory:".to_string(),
                "file::memory:?cache=shared".to_string(),
                "file:x?mode=memory".to_string(),
            ] {
                out.push(open_and(open(&p), |c| {
                    format!("({})", c.path().unwrap_or("none"))
                }));
            }
            out.join(" ")
        }
        "open_flags_and_uri_modes" => {
            let ro = OpenFlags::SQLITE_OPEN_READ_ONLY;
            let rw = OpenFlags::SQLITE_OPEN_READ_WRITE;
            let flags = [ro, rw, rw | OpenFlags::SQLITE_OPEN_CREATE];
            let mut out = Vec::new();
            make(second)?;
            for (i, f) in flags.iter().enumerate() {
                for m in [
                    "",
                    "mode=ro",
                    "mode=rw",
                    "mode=rwc",
                    "mode=memory",
                    "mode=x",
                    "mode=RO",
                    "cache=private",
                    "cache=x",
                    "immutable=1",
                    "immutable=0",
                    "nolock=on",
                ] {
                    let mut cell = Vec::new();
                    for p in [second, db] {
                        let _ = fs::remove_file(db);
                        let r =
                            open_flags(&format!("file:{p}?{m}"), *f | OpenFlags::SQLITE_OPEN_URI);
                        let r = open_and(r, |c| {
                            let read = get(c, "SELECT count(*) FROM sqlite_schema");
                            let ro = c.is_readonly("main");
                            let ro = ro.map_or_else(|e| err(&e), |b| b.to_string());
                            format!("{read},{ro},{}", sql(c, "CREATE TABLE IF NOT EXISTS u(x)"))
                        });
                        cell.push(format!("{r},{}", exists(db)));
                    }
                    out.push(format!("{i}{m}:{}", cell.join(";")));
                    // (what the cell before made must not decide the next)
                    let _ = fs::remove_file(second);
                    make(second)?;
                }
            }
            out.join(" ")
        }

        // ---- two engines of one process at one file
        "journal_of_other_engine_is_not_hot" => {
            make_big(db)?;
            let a = open(db)?;
            let m = attached(db)?;
            const X: &str = "SELECT count(*) || '/' || sum(x) FROM x.t";
            let mut out = vec![get(&m, X)];
            out.push(sql(
                &a,
                "PRAGMA cache_size=10; BEGIN IMMEDIATE; UPDATE t SET x=0 WHERE rowid=1;",
            ));
            out.push(format!("{},{}", get(&m, X), names(dir)));
            out.push(sql(&m, "INSERT INTO x.t VALUES (1, '')"));
            out.push(sql(&a, "UPDATE t SET x=0"));
            out.push(get(&m, X));
            let new = open_and(attached(db), |c| get(c, X));
            out.push(new);
            out.push(sql(&a, "ROLLBACK"));
            out.push(format!("{},{}", get(&m, X), names(dir)));
            out.push(sql(&m, "INSERT INTO x.t VALUES (1, '')"));
            out.push(get(&a, BIG));
            out.join(" ")
        }
        "reader_of_other_engine_holds_back_commit" => {
            make(db)?;
            let a = open(db)?;
            let m = attached(db)?;
            m.execute_batch("BEGIN; SELECT count(*) FROM x.t")?;
            let begin = sql(&a, "BEGIN IMMEDIATE; INSERT INTO t VALUES (3)");
            let refused = sql(&a, "COMMIT");
            // the lock is pending now: no new reader
            let new = open_and(attached(db), |c| get(c, "SELECT count(*) FROM x.t"));
            let old = get(&m, "SELECT count(*) FROM x.t");
            let end = sql(&m, "COMMIT");
            let commit = sql(&a, "COMMIT");
            let last = get(&m, "SELECT count(*) FROM x.t");
            format!("{begin} {refused} {new} {old} {end} {commit} {last}")
        }
        "threads_attached_delete" => threads(db, "DELETE")?,
        "threads_attached_persist" => threads(db, "PERSIST")?,
        "threads_attached_dotfile" => threads(&format!("file:{db}?vfs=unix-dotfile"), "DELETE")?,

        // ---- a database in memory-backed storage
        "in_dev_shm" => {
            let d = format!("/dev/shm/files-probe-{}", std::process::id());
            mkdir(&d);
            let p = format!("{d}/a.db");
            let r = make_wal(&p).and_then(|()| {
                let (a, b) = (open(&p)?, open(&p)?);
                let m = attached(&p)?;
                let r = format!(
                    "{} {} {} {}",
                    insert(&a),
                    insert(&b),
                    sql(&m, "INSERT INTO x.t VALUES (3)"),
                    count(&a)
                );
                drop((a, b, m));
                let mode = get(&open(&p)?, "PRAGMA journal_mode=DELETE");
                Ok(format!(
                    "{r} {mode} {} {}",
                    child("insert", &p, "-"),
                    names(&d)
                ))
            });
            let _ = fs::remove_dir_all(&d);
            r?
        }
        other => broken(&format!("unknown case {other}")),
    })
}
