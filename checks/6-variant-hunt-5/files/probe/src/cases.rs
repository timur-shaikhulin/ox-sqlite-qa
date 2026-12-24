//! The cases. `db` and `second` are DIR/a.db and DIR/b.db.
//!
//! SQLite says a connection must not be used across fork(). The cases respect
//! that but for these, whose names say it: `*_closes_*` (a forked process only
//! drops its copy of the connection, which Rust does by itself at the end of a
//! scope), `daemon_goes_on_*` and `unused_connection_*`.
use crate::tools::*;
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, Result};
use std::fs;
use std::os::unix::fs::symlink;
use std::time::{Duration, Instant};

/// The parent opens the database and ends without closing it, as a program
/// does that makes itself a daemon; the child goes on.
fn daemon(dir: &str, db: &str, how: &str, wal: bool) -> Result<String> {
    let made = alone(dir, "make", || make(db, wal));
    let p = fork_as(dir, "p");
    if p == 0 {
        let c = open(db)?;
        let first = format!("{},{}", count(&c), insert(&c));
        let me = std::process::id();
        if fork_as(dir, "d") == 0 {
            wait_orphaned(me);
            let text = match how {
                // (its copy of the connection stays open, and is not used)
                "opens_anew" => read_write(open(db)),
                "closes_then_opens" => {
                    drop(c);
                    read_write(open(db))
                }
                _ => {
                    let more = format!("{},{}", insert(&c), count(&c));
                    drop(c);
                    format!("{more},{}", read_write(open(db)))
                }
            };
            end(&text);
        }
        end(&first);
    }
    let first = said(dir, "p");
    reap(p);
    let d = said(dir, "d");
    let last = alone(dir, "last", || rows_ok(open(db)));
    Ok(format!("{made} p={first} d={d} last={last}"))
}

/// A process ends without closing, while one that it forked and that has
/// nothing to do with the database lives. Then another process comes.
fn orphan(dir: &str, db: &str, wal: bool) -> Result<String> {
    let made = alone(dir, "make", || make(db, wal));
    let p = fork_as(dir, "p");
    if p == 0 {
        let c = open(db)?;
        let first = format!("{},{}", count(&c), insert(&c));
        if fork_as(dir, "s") == 0 {
            wait_flag(dir, "stop");
            end("ended");
        }
        end(&first);
    }
    let first = said(dir, "p");
    reap(p);
    let next = alone(dir, "next", || read_write(open(db)));
    flag(dir, "stop");
    let s = said(dir, "s");
    let last = alone(dir, "last", || rows_ok(open(db)));
    Ok(format!("{made} p={first} next={next} {s} last={last}"))
}

/// A process closes its connection while one that it forked lives.
fn parent_closes(dir: &str, db: &str, wal: bool) -> Result<String> {
    let made = alone(dir, "make", || make(db, wal));
    let p = fork_as(dir, "p");
    if p == 0 {
        let c = open(db)?;
        let first = format!("{},{}", count(&c), insert(&c));
        let s = fork_as(dir, "s");
        if s == 0 {
            wait_flag(dir, "stop");
            end("ended");
        }
        drop(c);
        flag(dir, "closed");
        wait_flag(dir, "go");
        let again = read_write(open(db));
        flag(dir, "stop");
        reap(s);
        end(&format!("{first},{again}"));
    }
    wait_flag(dir, "closed");
    let next = alone(dir, "next", || read_write(open(db)));
    flag(dir, "go");
    let r = said(dir, "p");
    reap(p);
    let last = alone(dir, "last", || rows_ok(open(db)));
    Ok(format!("{made} p={r} next={next} last={last}"))
}

/// Processes that each open the file, insert one row and close it (`crash`:
/// end without closing), again and again and all at once. Who is refused
/// tries again, so every row must be there at the end.
fn in_turn(dir: &str, db: &str, wal: bool, crash: bool) -> String {
    let made = alone(dir, "make", || make(db, wal));
    let mut all = Vec::new();
    for w in 0..4 {
        let name = format!("w{w}");
        let pid = fork_as(dir, &name);
        if pid == 0 {
            for i in 0..15 {
                let r = if crash {
                    alone(dir, &format!("{name}-{i}"), || {
                        match insert_at_last(|| open(db)) {
                            Ok(_c) => end("ok"),
                            Err(e) => err(&e),
                        }
                    })
                } else {
                    match insert_at_last(|| open(db)) {
                        Ok(_) => "ok".to_string(),
                        Err(e) => err(&e),
                    }
                };
                if r != "ok" {
                    end(&format!("insert {i}: {r}"));
                }
            }
            end("15");
        }
        all.push((name, pid));
    }
    let mut out = vec![made];
    for (name, pid) in all {
        reap(pid);
        out.push(said(dir, &name));
    }
    out.push(alone(dir, "last", || rows_ok(open(db))));
    out.join(" ")
}

/// Three processes: one has the WAL database open, one forked by the one it
/// forked closes its copy of the connection. The first is alive all the time.
fn grandchild(dir: &str, db: &str, direct: bool, restart: bool) -> Result<String> {
    let made = alone(dir, "make", || make_big(db, true));
    let p = fork_as(dir, "p");
    if p == 0 {
        let c = open(db)?;
        let mut out = vec![sql(
            &c,
            "PRAGMA wal_autocheckpoint=0; UPDATE t SET x=2 WHERE rowid<=100",
        )];
        out.push(get(&c, BIG));
        let child = fork_as(dir, "child");
        if child == 0 {
            if direct {
                wait_flag(dir, "go");
                drop(c);
                end("closed");
            }
            let me = std::process::id();
            if fork_as(dir, "grandchild") == 0 {
                wait_orphaned(me);
                wait_flag(dir, "go");
                drop(c);
                end("closed");
            }
            end("ended");
        }
        if !direct {
            reap(child);
        }
        if restart {
            // (the log begins anew: what the other process knows of it is old)
            out.push(get(&c, "PRAGMA wal_checkpoint(RESTART)"));
        }
        out.push(sql(
            &c,
            "UPDATE t SET x=3 WHERE rowid>200; INSERT INTO t VALUES (5, 'new')",
        ));
        flag(dir, "go");
        if direct {
            out.push(said(dir, "child"));
            reap(child);
        } else {
            out.push(said(dir, "grandchild"));
        }
        out.push(format!("log={}", exists(&format!("{db}-wal"))));
        out.push(sql(&c, "INSERT INTO t VALUES (6, 'more')"));
        out.push(open_and(open(db), |b| get(b, BIG)));
        end(&out.join(" "));
    }
    let r = said(dir, "p");
    reap(p);
    let last = alone(dir, "last", || {
        open_and(open(db), |c| format!("{},{}", get(c, BIG), check(c)))
    });
    Ok(format!("{made} {r} last={last}"))
}

/// A thread is in a call of a connection to `db`, which has no lock on the
/// file, while the process forks; the child opens `file`.
fn fork_in_call(dir: &str, db: &str, file: &str) -> Result<String> {
    let mut made = alone(dir, "make", || make(db, false));
    if file != db {
        made = alone(dir, "make2", || make(file, false));
    }
    let p = fork_as(dir, "p");
    if p == 0 {
        let c = open_unix(db)?;
        let first = count(&c);
        let d = dir.to_string();
        c.create_scalar_function("slow", 0, FunctionFlags::SQLITE_UTF8, move |_| {
            flag(&d, "running");
            std::thread::sleep(Duration::from_secs(3));
            Ok(7i64)
        })?;
        let t = std::thread::spawn(move || get(&c, "SELECT slow()"));
        wait_flag(dir, "running");
        let child = fork_as(dir, "child");
        if child == 0 {
            let r = read_write(open_unix(file));
            end(&r);
        }
        let slow = t.join().unwrap_or_else(|_| "panic".to_string());
        let r = said(dir, "child");
        stop(child);
        end(&format!("{first} slow={slow} child={r}"));
    }
    // (the answer of p comes after its child's time is over)
    let mut r = said(dir, "p");
    if r.starts_with("no answer") {
        r = said(dir, "p");
    }
    stop(p);
    let last = alone(dir, "last", || rows_ok(open_unix(file)));
    Ok(format!("{made} {r} last={last}"))
}

/// What a process may be told that wants a WAL database which another one has
/// open: the rows, or (the documented limit of ox-sqlite) that it is locked.
fn read_or_locked(r: &str) -> String {
    if r == "3" || r.ends_with("err(DatabaseBusy,5)") {
        "read or locked".to_string()
    } else {
        r.to_string()
    }
}

fn wal_reader(dir: &str, db: &str, uri: &str, deny: bool) -> Result<String> {
    let made = alone(dir, "make", || make(db, true));
    let p = fork_as(dir, "p");
    if p == 0 {
        let c = open_unix(db)?;
        let first = insert(&c);
        flag(dir, "open");
        wait_flag(dir, "go");
        let then = format!("{first},{},{}", insert(&c), count(&c));
        drop(c);
        end(&then);
    }
    wait_flag(dir, "open");
    // (ox-sqlite need not have an index file)
    let mut files = vec![db.to_string(), format!("{db}-wal"), format!("{db}-shm")];
    files.retain(|f| exists(f));
    if deny {
        for f in &files {
            chmod(f, 0o444);
        }
        if fs::OpenOptions::new().write(true).open(db).is_ok() {
            broken("this user may write a file of mode 0444 (root?)");
        }
    }
    let r = alone(dir, "reader", || open_and(open(uri), count));
    if deny {
        for f in &files {
            chmod(f, 0o644);
        }
    }
    flag(dir, "go");
    let then = said(dir, "p");
    reap(p);
    Ok(format!("{made} reader={} p={then}", read_or_locked(&r)))
}

/// Another process waits for a file (20 s at the most) that this one gives
/// back after a while: by closing it, or by its end.
fn waiting(dir: &str, db: &str, close: bool) -> Result<String> {
    let made = alone(dir, "make", || make(db, true));
    let p = fork_as(dir, "p");
    if p == 0 {
        let c = open(db)?;
        let first = insert(&c);
        flag(dir, "open");
        std::thread::sleep(Duration::from_millis(700));
        if close {
            drop(c);
        }
        end(&first);
    }
    wait_flag(dir, "open");
    let next = alone(dir, "next", || {
        open_and(open(db), |c| {
            match c.busy_timeout(Duration::from_secs(15)) {
                Ok(()) => insert(c),
                Err(e) => err(&e),
            }
        })
    });
    let first = said(dir, "p");
    reap(p);
    let last = alone(dir, "last", || rows_ok(open(db)));
    Ok(format!("{made} p={first} next={next} last={last}"))
}

/// The time to open, fill and close 20 new databases, the best of 7.
fn open_time(dir: &str, tag: &str) -> Duration {
    let mut best = Duration::MAX;
    for round in 0..7 {
        let start = Instant::now();
        for i in 0..20 {
            let r = open_and(open(&format!("{dir}/{tag}{round}-{i}.db")), |c| {
                sql(c, "PRAGMA synchronous=OFF; CREATE TABLE t(x)")
            });
            if r != "ok" {
                broken(&r);
            }
        }
        best = best.min(start.elapsed());
    }
    best
}

pub fn run(case: &str, dir: &str) -> Result<String> {
    let db = &format!("{dir}/a.db");
    let second = &format!("{dir}/b.db");
    let ro_shm = &format!("file:{db}?readonly_shm=1");
    Ok(match case {
        "control_version" => rusqlite::version().to_string(),
        // Forked before any database was opened: two ordinary processes.
        "control_fork_before_first_open" => {
            let made = alone(dir, "make", || make(db, true));
            let a = alone(dir, "a", || read_write(open(db)));
            let b = alone(dir, "b", || read_write(open(db)));
            format!("{made} {a} {b} {}", rows_ok(open(db)))
        }
        // The locks of a process stay when one that it forked just ends.
        "control_child_ends_in_transaction" => {
            let made = alone(dir, "make", || make(db, false));
            let p = fork_as(dir, "p");
            if p == 0 {
                let c = open_unix(db)?;
                let begin = sql(&c, "BEGIN IMMEDIATE; INSERT INTO t VALUES (3)");
                let child = fork_as(dir, "child");
                if child == 0 {
                    end("ended");
                }
                reap(child);
                flag(dir, "ended");
                wait_flag(dir, "go");
                let commit = sql(&c, "COMMIT");
                end(&format!("{begin},{commit}"));
            }
            wait_flag(dir, "ended");
            let other = alone(dir, "other", || read_write(open_unix(db)));
            flag(dir, "go");
            let r = said(dir, "p");
            reap(p);
            let last = alone(dir, "last", || rows_ok(open_unix(db)));
            format!("{made} other={other} p={r} last={last}")
        }

        // ---- a forked process drops its copy of a connection
        "child_closes_wal" => grandchild(dir, db, true, false)?,
        "grandchild_closes_wal" => grandchild(dir, db, false, false)?,
        "grandchild_closes_wal_after_restart" => grandchild(dir, db, false, true)?,
        "orphan_closes_wal_after_parents_commits" => {
            let made = alone(dir, "make", || make(db, true));
            let p = fork_as(dir, "p");
            if p == 0 {
                let c = open(db)?;
                sql(&c, "PRAGMA wal_autocheckpoint=0");
                let mut done = vec![insert(&c)];
                let me = std::process::id();
                if fork_as(dir, "child") == 0 {
                    wait_orphaned(me);
                    drop(c);
                    end("closed");
                }
                done.extend((0..100).map(|_| insert(&c)));
                let n = done.iter().filter(|r| *r == "ok1").count();
                end(&n.to_string());
            }
            let n = said(dir, "p");
            reap(p);
            let child = said(dir, "child");
            let last = alone(dir, "last", || rows_ok(open(db)));
            format!("{made} inserted={n} {child} last={last}")
        }
        // The parent's transaction reads the same rows to its end. All with
        // the VFS "unix", which lets the third process in.
        "child_closes_in_parents_read" => {
            let made = alone(dir, "make", || make_big(db, false));
            let p = fork_as(dir, "p");
            if p == 0 {
                let c = open_unix(db)?;
                sql(&c, "PRAGMA cache_size=5; BEGIN");
                let before = get(&c, BIG);
                let child = fork_as(dir, "child");
                if child == 0 {
                    drop(c);
                    end("closed");
                }
                let r = said(dir, "child");
                reap(child);
                flag(dir, "closed");
                wait_flag(dir, "written");
                let after = get(&c, BIG);
                let commit = sql(&c, "COMMIT");
                end(&format!("{before} {r} {after} {commit}"));
            }
            wait_flag(dir, "closed");
            let w = alone(dir, "w", || {
                open_and(open_unix(db), |c| sql(c, "UPDATE t SET x=7"))
            });
            flag(dir, "written");
            let r = said(dir, "p");
            reap(p);
            format!("{made} writer={w} p={r}")
        }
        // The same in WAL mode, where the lock says that the log is in use.
        "child_closes_wal_then_exclusive_process" => {
            let made = alone(dir, "make", || make(db, true));
            let p = fork_as(dir, "p");
            if p == 0 {
                let c = open_unix(db)?;
                let first = insert(&c);
                let child = fork_as(dir, "child");
                if child == 0 {
                    drop(c);
                    end("closed");
                }
                let r = said(dir, "child");
                reap(child);
                flag(dir, "closed");
                wait_flag(dir, "go");
                let more = insert(&c);
                let log = exists(&format!("{db}-wal"));
                end(&format!("{first} {r} {more} log={log}"));
            }
            wait_flag(dir, "closed");
            let other = alone(dir, "other", || {
                open_and(open_unix(db), |c| {
                    sql(c, "PRAGMA locking_mode=EXCLUSIVE");
                    insert(c)
                })
            });
            flag(dir, "go");
            let r = said(dir, "p");
            reap(p);
            let last = alone(dir, "last", || rows_ok(open_unix(db)));
            format!("{made} other={other} p={r} last={last}")
        }

        // ---- the parent ends without closing
        "daemon_opens_anew_delete" => daemon(dir, db, "opens_anew", false)?,
        "daemon_opens_anew_wal" => daemon(dir, db, "opens_anew", true)?,
        "daemon_closes_then_opens_delete" => daemon(dir, db, "closes_then_opens", false)?,
        "daemon_closes_then_opens_wal" => daemon(dir, db, "closes_then_opens", true)?,
        "daemon_goes_on_with_connection_delete" => daemon(dir, db, "goes_on", false)?,
        "daemon_goes_on_with_connection_wal" => daemon(dir, db, "goes_on", true)?,
        "orphan_beside_next_process_delete" => orphan(dir, db, false)?,
        "orphan_beside_next_process_wal" => orphan(dir, db, true)?,
        // The parent ends in a transaction that is partly in the file.
        "orphan_beside_hot_journal" => {
            let made = alone(dir, "make", || make_big(db, false));
            let p = fork_as(dir, "p");
            if p == 0 {
                let c = open_unix(db)?;
                let first = get(&c, BIG);
                if fork_as(dir, "s") == 0 {
                    wait_flag(dir, "stop");
                    end("ended");
                }
                let begin = sql(&c, "PRAGMA cache_size=10; BEGIN; UPDATE t SET x=0;");
                end(&format!("{first} {begin}"));
            }
            let r = said(dir, "p");
            reap(p);
            let next = alone(dir, "next", || {
                open_and(open_unix(db), |c| format!("{},{}", get(c, BIG), check(c)))
            });
            flag(dir, "stop");
            let s = said(dir, "s");
            let last = alone(dir, "last", || {
                open_and(open_unix(db), |c| format!("{},{}", get(c, BIG), check(c)))
            });
            format!("{made} p={r} next={next} {s} last={last}")
        }

        // ---- the parent goes on or closes, the child opens for itself
        "parent_closes_child_stays_delete" => parent_closes(dir, db, false)?,
        "parent_closes_child_stays_wal" => parent_closes(dir, db, true)?,
        "child_opens_and_closes_in_parents_read" => {
            let made = alone(dir, "make", || make_big(db, false));
            let p = fork_as(dir, "p");
            if p == 0 {
                let c = open_unix(db)?;
                sql(&c, "BEGIN");
                let before = get(&c, BIG);
                let child = fork_as(dir, "child");
                if child == 0 {
                    let r = open_and(open_unix(db), |b| {
                        format!("{},{}", get(b, BIG), sql(b, "UPDATE t SET x=5"))
                    });
                    end(&r);
                }
                let r = said(dir, "child");
                reap(child);
                flag(dir, "closed");
                wait_flag(dir, "written");
                let after = get(&c, BIG);
                end(&format!("{before} child={r} {after}"));
            }
            wait_flag(dir, "closed");
            let w = alone(dir, "w", || {
                open_and(open_unix(db), |c| sql(c, "UPDATE t SET x=7"))
            });
            flag(dir, "written");
            let r = said(dir, "p");
            reap(p);
            format!("{made} p={r} writer={w}")
        }
        // Workers of a server that has the database open and is idle.
        "workers_open_anew" => {
            let made = alone(dir, "make", || make(db, false));
            let p = fork_as(dir, "p");
            if p == 0 {
                let c = open_unix(db)?;
                let first = count(&c);
                let mut all = Vec::new();
                for w in 0..4 {
                    let name = format!("w{w}");
                    let pid = fork_as(dir, &name);
                    if pid == 0 {
                        let mine = open_unix(db)?;
                        sql(&mine, "PRAGMA synchronous=OFF");
                        let start = Instant::now();
                        let mut done = 0;
                        while done < 25 && start.elapsed() < Duration::from_secs(40) {
                            match mine.execute("INSERT INTO t VALUES (9)", []) {
                                Ok(_) => done += 1,
                                Err(e) if is_busy(&e) => {
                                    std::thread::sleep(Duration::from_millis(1));
                                }
                                Err(e) => end(&format!("{done} then {}", err(&e))),
                            }
                        }
                        drop(mine);
                        end(&done.to_string());
                    }
                    all.push((name, pid));
                }
                let mut out = vec![first];
                for (name, pid) in all {
                    reap(pid);
                    out.push(said(dir, &name));
                }
                out.push(count(&c));
                out.push(insert(&c));
                drop(c);
                end(&out.join(" "));
            }
            reap(p);
            let r = said(dir, "p");
            let last = alone(dir, "last", || rows_ok(open_unix(db)));
            format!("{made} {r} last={last}")
        }
        "child_changes_directory" => {
            let sub = format!("{dir}/sub");
            mkdir(&sub);
            io("chdir", std::env::set_current_dir(dir));
            let made = alone(dir, "make", || make("a.db", false));
            let p = fork_as(dir, "p");
            if p == 0 {
                let c = open("a.db")?;
                let first = insert(&c);
                let child = fork_as(dir, "child");
                if child == 0 {
                    io("chdir", std::env::set_current_dir("sub"));
                    let r = format!("{},{}", make("a.db", false), read_write(open("a.db")));
                    end(&r);
                }
                let r = said(dir, "child");
                reap(child);
                let then = format!("{},{}", insert(&c), count(&c));
                drop(c);
                end(&format!("{first} child={r} {then}"));
            }
            let r = said(dir, "p");
            reap(p);
            let last = alone(dir, "last", || {
                format!(
                    "{} {}",
                    rows_ok(open(db)),
                    rows_ok(open(&format!("{sub}/a.db")))
                )
            });
            format!("{made} {r} last={last}")
        }
        "fork_beside_running_call_same_file" => fork_in_call(dir, db, db)?,
        "fork_beside_running_call_other_file" => fork_in_call(dir, db, second)?,
        // Opened before the fork, first used after it, by both processes.
        // (SQLite's locks are a process's, so it refuses one of them.)
        "unused_connection_in_both" => {
            let made = alone(dir, "make", || make(db, false));
            let p = fork_as(dir, "p");
            if p == 0 {
                let c = open_unix(db)?;
                let child = fork_as(dir, "child");
                if child == 0 {
                    wait_flag(dir, "go");
                    let r = insert(&c);
                    end(&r);
                }
                let begin = sql(&c, "BEGIN IMMEDIATE; INSERT INTO t VALUES (3)");
                flag(dir, "go");
                let r = said(dir, "child");
                reap(child);
                let commit = sql(&c, "COMMIT");
                end(&format!("{begin} child={r} {commit}"));
            }
            let r = said(dir, "p");
            reap(p);
            let last = alone(dir, "last", || rows_ok(open_unix(db)));
            format!("{made} {r} last={last}")
        }
        // A program that is started gets none of the descriptors.
        "started_program_inherits_nothing" => {
            let made = make(db, true);
            let c = open(db)?;
            let first = insert(&c);
            let out = std::process::Command::new("sh")
                .args(["-c", "ls -l /proc/self/fd | grep -c 'a\\.db'"])
                .output();
            let out = io("sh", out);
            let n = String::from_utf8_lossy(&out.stdout).trim().to_string();
            format!("{made} {first} {n} {}", insert(&c))
        }

        // ---- several processes, one after the other or waiting
        "processes_in_turn_delete" => in_turn(dir, db, false, false),
        "processes_in_turn_wal" => in_turn(dir, db, true, false),
        "processes_in_turn_wal_without_closing" => in_turn(dir, db, true, true),
        "waiting_process_after_close" => waiting(dir, db, true)?,
        "waiting_process_after_end" => waiting(dir, db, false)?,

        // ---- an index that a process may only read
        "wal_reader_readonly_shm_other_process" => wal_reader(
            dir,
            db,
            &format!("file:{db}?vfs=unix&readonly_shm=1"),
            false,
        )?,
        "wal_reader_other_process" => wal_reader(dir, db, &format!("file:{db}?vfs=unix"), false)?,
        "wal_reader_mode_ro_other_process" => {
            wal_reader(dir, db, &format!("file:{db}?vfs=unix&mode=ro"), false)?
        }
        "wal_reader_files_not_writable_other_process" => {
            wal_reader(dir, db, &format!("file:{db}?vfs=unix"), true)?
        }
        "readonly_shm_after_the_writer_left" => {
            let made = make(db, true);
            let a = open(db)?;
            let mut out = vec![made, insert(&a)];
            let m = attached(ro_shm)?;
            out.push(get(&m, ATTACHED));
            drop(a);
            out.push(get(&m, ATTACHED));
            let b = open(db)?;
            out.push(insert(&b));
            out.push(get(&m, ATTACHED));
            out.push(insert(&b));
            drop(b);
            out.push(get(&m, ATTACHED));
            drop(m);
            out.push(rows_ok(open(db)));
            out.join(" ")
        }
        // (SQLite looks at the parameter only where the process has the
        // index not open yet)
        "readonly_shm_beside_writer_writes" => {
            let made = make(db, true);
            let a = open(db)?;
            let first = insert(&a);
            let m = attached(ro_shm)?;
            let read = get(&m, ATTACHED);
            let wrote = sql(&m, "INSERT INTO x.t VALUES (5)");
            format!("{made} {first} {read} {wrote} {}", count(&a))
        }
        "readonly_shm_alone" => {
            let made = make(db, true);
            let r = open_and(open(ro_shm), |c| format!("{},{}", count(c), insert(c)));
            format!("{made} {r} {}", rows_ok(open(db)))
        }
        // More than one part of the index (4062 pages are in the first).
        "readonly_shm_long_log" => {
            let made = make(db, true);
            let a = open(db)?;
            let mut out = vec![made, sql(&a, "PRAGMA wal_autocheckpoint=0"), insert(&a)];
            let m = attached(ro_shm)?;
            out.push(get(&m, ATTACHED));
            out.push(sql(
                &a,
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<9000)
                 INSERT INTO t SELECT zeroblob(4000) FROM n;",
            ));
            out.push(get(&m, ATTACHED));
            out.push(get(&m, "PRAGMA x.integrity_check"));
            out.push(get(&a, "PRAGMA wal_checkpoint(TRUNCATE)"));
            out.push(insert(&a));
            out.push(get(&m, ATTACHED));
            out.push(sql(&a, "UPDATE t SET x=1"));
            out.push(get(&m, "SELECT count(*) || '/' || sum(x) FROM x.t"));
            out.join(" ")
        }

        // ---- descriptors, and what a failed open leaves behind
        "descriptors_attached_wal_many" => {
            let made = make(db, true);
            let mut all = Vec::new();
            let mut stop = String::new();
            for _ in 0..100 {
                let r = attached(db).map(|m| (get(&m, ATTACHED), m));
                match r {
                    Ok((n, m)) if n == "2" => all.push(m),
                    Ok((n, _)) => stop = n,
                    Err(e) => stop = err(&e),
                }
                if !stop.is_empty() {
                    break;
                }
            }
            format!("{made} {} worked {stop}", all.len())
        }
        "failed_opens_without_descriptors" => {
            let mut out = vec![make(db, true)];
            for free in 0..8 {
                with_free_descriptors(free, || {
                    // (the engines need different numbers: not compared)
                    let a = open_and(attached(db), |m| get(m, ATTACHED));
                    let b = open_and(open(db), count);
                    eprintln!("note: {free} free: attached {a}, main {b}");
                });
                out.push(read_write(open(db)));
            }
            out.push(exists(&format!("{db}-wal")).to_string());
            rename(db, second);
            out.push(read_write(open(second)));
            out.join(" ")
        }
        "failed_open_of_unreadable_log" => {
            // (a log that a process left which ended without closing)
            let made = alone(dir, "make", || {
                let r = make(db, true);
                match open(db) {
                    Ok(c) => end(&format!("{r},{}", insert(&c))),
                    Err(e) => err(&e),
                }
            });
            let log = format!("{db}-wal");
            chmod(&log, 0o000);
            if fs::File::open(&log).is_ok() {
                broken("this user may read a file of mode 0000 (root?)");
            }
            let mut out = vec![made, open_and(open(db), count)];
            out.push(open_and(attached(db), |m| get(m, ATTACHED)));
            chmod(&log, 0o644);
            rename(db, second);
            rename(&log, &format!("{second}-wal"));
            out.push(read_write(open(second)));
            out.push(rows_ok(open(second)));
            out.join(" ")
        }

        // ---- names that become other files while the first is open
        "symbolic_links_switched" => {
            for (d, rows) in [("d1", 0), ("d2", 3)] {
                mkdir(&format!("{dir}/{d}"));
                let p = format!("{dir}/{d}/x.db");
                make(&p, true);
                let c = open(&p)?;
                for _ in 0..rows {
                    insert(&c);
                }
            }
            let link = format!("{dir}/cur");
            let name = format!("{link}/x.db");
            io("symlink", symlink("d1", &link));
            let a = open(&name)?;
            let mut out = vec![insert(&a), count(&a)];
            io("remove", fs::remove_file(&link));
            io("symlink", symlink("d2", &link));
            let b = open(&name)?;
            out.push(format!("{},{}", insert(&b), count(&b)));
            let m = attached(&name)?;
            out.push(get(&m, ATTACHED));
            out.push(format!("{},{}", insert(&a), count(&a)));
            drop((a, b, m));
            for d in ["d1", "d2"] {
                out.push(rows_ok(open(&format!("{dir}/{d}/x.db"))));
            }
            out.join(" ")
        }
        "directory_replaced_wal" => {
            let (d, old) = (format!("{dir}/d"), format!("{dir}/old"));
            let p = format!("{d}/x.db");
            mkdir(&d);
            make(&p, true);
            let a = open(&p)?;
            let mut out = vec![insert(&a)];
            rename(&d, &old);
            mkdir(&d);
            out.push(make(&p, true));
            let b = open(&p)?;
            out.push(format!("{},{}", insert(&b), insert(&b)));
            out.push(format!("{},{}", insert(&a), count(&a)));
            drop(a);
            out.push(format!("{},{}", insert(&b), count(&b)));
            drop(b);
            out.push(rows_ok(open(&p)));
            out.push(rows_ok(open(&format!("{old}/x.db"))));
            out.join(" ")
        }

        // ---- speed: opening a database beside 200 open ones
        "time_open_beside_many_open" => {
            let few = open_time(dir, "few");
            let mut all: Vec<Connection> = Vec::new();
            for i in 0..200 {
                let c = open(&format!("{dir}/open{i}.db"))?;
                c.execute_batch("PRAGMA synchronous=OFF; CREATE TABLE t(x)")?;
                all.push(c);
            }
            let many = open_time(dir, "many");
            eprintln!("20 databases: {few:?} alone, {many:?} beside {}", all.len());
            if many < few * 3 + Duration::from_millis(5) {
                "not slower than 3 times".to_string()
            } else {
                "more than 3 times slower".to_string()
            }
        }
        other => broken(&format!("unknown case {other}")),
    })
}
