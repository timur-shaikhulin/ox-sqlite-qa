use crate::util::{
    beside, err_code, exists_any, fill_table, int, integrity, kill_and_wait, list_files, say,
    say_ok, shell, spawn_fcntl_holder, spawn_role, text, wait_ready,
};
use rusqlite::{Connection, OpenFlags, Result};
use std::fs;
use std::io::Write;
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

pub const CASES: &[&str] = &[
    // excl / vfs variants (#247)
    "fld_unix_excl_ro_on_wal",
    "fld_unix_excl_ro_on_wal_with_frames",
    "fld_unix_excl_attach_ro_on_wal",
    "fld_unix_none_and_dotfile_on_wal",
    "fld_immutable_on_wal_and_hot_journal",
    "brl_unix_excl_ro_on_wal",
    "brl_unix_excl_attach_ro_on_wal",
    // 0-page DB concurrent / journal_synced / may_begin / guard_without_pages
    "fld_zero_page_open_then_orig_write_modes",
    "fld_zero_page_select_rollback_then_orig",
    "fld_zero_page_attached_aux_orig_write",
    "fld_zero_page_sync_off_and_exclusive",
    "brl_zero_page_open_then_orig_write_modes",
    "brl_zero_page_attached_aux_orig_write",
    "brl_attached_aux_orig_write",
    // hot journal & zeroed WAL -shm & cp -r recovery
    "fld_hot_journal_delete_truncate_persist",
    "brl_hot_journal_delete_truncate_persist",
    "fld_wal_zeroed_shm_recovery",
    "brl_wal_zeroed_shm_recovery",
    "fld_cp_r_crashed_db_and_rename",
    // /proc/locks > 32KB churn & EMFILE around access/fsync
    "fld_proc_locks_32kb_churn",
    "fld_emfile_0page_commit_and_access",
    "brl_emfile_0page_commit_and_access",
    "fld_open_dir_cantopen",
    // oxlift 0.2.31 per-connection Library + behind()/catch_up() + multi-region SHM
    "fld_same_proc_wal_two_conns_behind_and_nomutex",
    "fld_same_proc_wal_multipage_shm",
    "fld_wal_reopen_after_checkpoint_two_conns",
];

pub fn run_child(role: &str, args: &[&str]) -> Option<()> {
    match role {
        "spill_kill" => {
            let db = Path::new(args[0]);
            let mode = args[1];
            let c = Connection::open(db).unwrap();
            c.execute_batch(&format!(
                "PRAGMA journal_mode={mode};
                 PRAGMA cache_size=5;
                 BEGIN;
                 UPDATE t SET v='uncommitted', b=zeroblob(900) WHERE id <= 120;"
            ))
            .unwrap();
            println!("READY");
            std::io::stdout().flush().ok();
            std::thread::sleep(Duration::from_secs(60));
            Some(())
        }
        "wal_kill" => {
            let db = Path::new(args[0]);
            let c = Connection::open(db).unwrap();
            c.execute_batch(
                "PRAGMA journal_mode=WAL;
                 INSERT INTO t VALUES (999, 'wal_committed', zeroblob(100));
                 BEGIN;
                 INSERT INTO t VALUES (1000, 'wal_uncommitted', zeroblob(100));",
            )
            .unwrap();
            println!("READY");
            std::io::stdout().flush().ok();
            std::thread::sleep(Duration::from_secs(60));
            Some(())
        }
        _ => None,
    }
}

fn make_wal_db(db: &Path, checkpoint: bool) -> Result<()> {
    let c = Connection::open(db)?;
    c.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);
         INSERT INTO t VALUES (1, 'one'), (2, 'two');",
    )?;
    if checkpoint {
        c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    }
    Ok(())
}

fn make_wal_with_leftover_files(db: &Path) -> Result<()> {
    let wal_bytes = fs::read(beside(db, "-wal")).unwrap_or_default();
    let shm_bytes = fs::read(beside(db, "-shm")).unwrap_or_default();
    let dst = db.with_file_name("snap.db");
    fs::copy(db, &dst).unwrap();
    if !wal_bytes.is_empty() {
        fs::write(beside(&dst, "-wal"), &wal_bytes).unwrap();
    }
    if !shm_bytes.is_empty() {
        fs::write(beside(&dst, "-shm"), &shm_bytes).unwrap();
    }
    Ok(())
}

fn open_uri(uri: &str, flags: OpenFlags) -> Result<Connection> {
    Connection::open_with_flags(uri, flags | OpenFlags::SQLITE_OPEN_URI)
}

fn lower_fd_limit(target_soft: u64) -> libc::rlimit {
    let mut old = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    unsafe {
        assert_eq!(libc::getrlimit(libc::RLIMIT_NOFILE, &mut old), 0);
        let new = libc::rlimit {
            rlim_cur: target_soft.min(old.rlim_max),
            rlim_max: old.rlim_max,
        };
        assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &new), 0);
    }
    old
}

fn restore_fd_limit(old: libc::rlimit) {
    unsafe {
        let _ = libc::setrlimit(libc::RLIMIT_NOFILE, &old);
    }
}

fn open_until_emfile() -> Vec<fs::File> {
    let mut held = Vec::new();
    while let Ok(f) = fs::File::open("/dev/null") {
        held.push(f);
        if held.len() > 4096 {
            break;
        }
    }
    held
}

pub fn run(case: &str, dir: &Path) -> Result<Option<String>> {
    let out = match case {
        "fld_unix_excl_ro_on_wal" | "brl_unix_excl_ro_on_wal" => {
            let db = dir.join("w.db");
            make_wal_db(&db, false)?;
            let snap = dir.join("snap.db");
            make_wal_with_leftover_files(&db)?;
            let uri = format!("file:{}?vfs=unix-excl&mode=ro", snap.display());
            let r = match open_uri(&uri, OpenFlags::SQLITE_OPEN_READ_ONLY) {
                Ok(c) => {
                    let q = say(int(&c, "SELECT count(*) FROM t"));
                    let m = say(text(&c, "PRAGMA journal_mode"));
                    drop(c);
                    format!("q={q},mode={m}")
                }
                Err(e) => err_code(&e),
            };
            let files_after = list_files(dir);
            let shm_exists = exists_any(&beside(&snap, "-shm"));
            let wal_exists = exists_any(&beside(&snap, "-wal"));
            format!("res={r} shm={shm_exists} wal={wal_exists} files=[{files_after}]")
        }
        "fld_unix_excl_ro_on_wal_with_frames" => {
            let db = dir.join("wf.db");
            let c = Connection::open(&db)?;
            c.execute_batch(
                "PRAGMA journal_mode=WAL;
                 CREATE TABLE t(x INT);
                 INSERT INTO t VALUES (1), (2);",
            )?;
            let snap = dir.join("snapf.db");
            fs::copy(&db, &snap).unwrap();
            if let Ok(wb) = fs::read(beside(&db, "-wal")) {
                fs::write(beside(&snap, "-wal"), wb).unwrap();
            }
            drop(c);
            let uri = format!("file:{}?vfs=unix-excl&mode=ro", snap.display());
            let r = match open_uri(&uri, OpenFlags::SQLITE_OPEN_READ_ONLY) {
                Ok(c2) => {
                    let q = say(int(&c2, "SELECT sum(x) FROM t"));
                    drop(c2);
                    q
                }
                Err(e) => err_code(&e),
            };
            format!("res={r} shm={}", exists_any(&beside(&snap, "-shm")))
        }
        "fld_unix_excl_attach_ro_on_wal" | "brl_unix_excl_attach_ro_on_wal" => {
            let main_db = dir.join("main.db");
            let aux_db = dir.join("aux.db");
            Connection::open(&main_db)?.execute_batch("CREATE TABLE m(x INT); INSERT INTO m VALUES (10);")?;
            make_wal_db(&aux_db, false)?;
            let snap = dir.join("snap_aux.db");
            fs::copy(&aux_db, &snap).unwrap();
            if let Ok(wb) = fs::read(beside(&aux_db, "-wal")) {
                fs::write(beside(&snap, "-wal"), wb).unwrap();
            }
            let c = Connection::open(&main_db)?;
            let att_uri = format!("file:{}?vfs=unix-excl&mode=ro", snap.display());
            let ar = say_ok(c.execute("ATTACH ?1 AS a", [&att_uri]).map(|_| ()));
            let qr = say(int(&c, "SELECT (SELECT sum(x) FROM m) + (SELECT count(*) FROM a.t)"));
            let dr = say_ok(c.execute_batch("DETACH a"));
            drop(c);
            format!(
                "att={ar} q={qr} det={dr} shm={} wal={}",
                exists_any(&beside(&snap, "-shm")),
                exists_any(&beside(&snap, "-wal"))
            )
        }
        "fld_unix_none_and_dotfile_on_wal" => {
            let mut parts = Vec::new();
            for vfs in ["unix-none", "unix-dotfile"] {
                let db = dir.join(format!("{vfs}.db"));
                let uri = format!("file:{}?vfs={vfs}", db.display());
                let c = open_uri(&uri, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)?;
                let jm = say(text(&c, "PRAGMA journal_mode=WAL"));
                let w = say_ok(c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);"));
                let r = say(int(&c, "SELECT count(*) FROM t"));
                drop(c);
                let c2 = open_uri(&uri, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
                let r2 = say(int(&c2, "SELECT count(*) FROM t"));
                drop(c2);
                parts.push(format!("{vfs}:jm={jm},w={w},r={r},r2={r2}"));
            }
            parts.push(format!("files=[{}]", list_files(dir)));
            parts.join(" ; ")
        }
        "fld_immutable_on_wal_and_hot_journal" => {
            let wdb = dir.join("iw.db");
            make_wal_db(&wdb, true)?;
            let uri_w = format!("file:{}?immutable=1", wdb.display());
            let r_w = say(int(
                &open_uri(&uri_w, OpenFlags::SQLITE_OPEN_READ_ONLY)?,
                "SELECT count(*) FROM t",
            ));

            let hdb = dir.join("ih.db");
            fill_table(&hdb, "committed", 50)?;
            let mut child = spawn_role(&env_bin(), "spill_kill", &[&hdb.display().to_string(), "DELETE"]);
            wait_ready(&mut child);
            kill_and_wait(child);
            let uri_h = format!("file:{}?immutable=1", hdb.display());
            let c_h = open_uri(&uri_h, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let r_h = say(text(&c_h, "SELECT count(*) || ':' || min(v) FROM t"));
            drop(c_h);
            // Normal open after immutable still rolls back hot journal
            let c_n = Connection::open(&hdb)?;
            let r_n = say(text(&c_n, "SELECT count(*) || ':' || min(v) || ':' || max(v) FROM t"));
            let ic = integrity(&c_n);
            format!("wal_imm={r_w} hot_imm={r_h} hot_norm={r_n} ic={ic}")
        }
        "fld_zero_page_open_then_orig_write_modes" | "brl_zero_page_open_then_orig_write_modes" => {
            let mut parts = Vec::new();
            for mode in ["DELETE", "TRUNCATE", "PERSIST", "WAL"] {
                let db = dir.join(format!("zp_{mode}.db"));
                let c = Connection::open(&db)?;
                // 0-page DB; external sqlite3 creates table & inserts row
                let sh = shell(
                    &db,
                    &format!("PRAGMA journal_mode={mode}; CREATE TABLE theirs(x INT); INSERT INTO theirs VALUES (7);"),
                );
                let cr = say_ok(c.execute_batch("CREATE TABLE mine(x INT); INSERT INTO mine VALUES (8);"));
                let q = say(int(&c, "SELECT (SELECT sum(x) FROM theirs) * 10 + (SELECT sum(x) FROM mine)"));
                let ic = integrity(&c);
                drop(c);
                parts.push(format!("{mode}:sh={sh},cr={cr},q={q},ic={ic}"));
            }
            parts.join(" ; ")
        }
        "fld_zero_page_select_rollback_then_orig" => {
            let db = dir.join("zpsr.db");
            let c = open_uri(&format!("file:{}?vfs=unix", db.display()), OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)?;
            let b1 = say_ok(c.execute_batch("BEGIN; SELECT count(*) FROM sqlite_schema;"));
            let rb = say_ok(c.execute_batch("ROLLBACK;"));
            let sh = shell(&db, "CREATE TABLE theirs(x INT); INSERT INTO theirs VALUES (11);");
            let cr = say_ok(c.execute_batch("BEGIN; CREATE TABLE mine(x INT); INSERT INTO mine VALUES (22); COMMIT;"));
            let q = say(int(&c, "SELECT (SELECT sum(x) FROM theirs) + (SELECT sum(x) FROM mine)"));
            let ic = integrity(&c);
            format!("b1={b1} rb={rb} sh={sh} cr={cr} q={q} ic={ic}")
        }
        "fld_zero_page_attached_aux_orig_write" | "brl_zero_page_attached_aux_orig_write" => {
            let main_db = dir.join("zm.db");
            let aux_db = dir.join("za.db");
            Connection::open(&main_db)?.execute_batch("CREATE TABLE m(x INT); INSERT INTO m VALUES (1);")?;
            let c = open_uri(&format!("file:{}?vfs=unix", main_db.display()), OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)?;
            c.execute("ATTACH ?1 AS aux", [&format!("file:{}?vfs=unix", aux_db.display())])?;
            // aux_db has 0 pages while main_db has pages
            let sh = shell(&aux_db, "CREATE TABLE t_ext(x INT); INSERT INTO t_ext VALUES (5);");
            let wr = say_ok(c.execute_batch("BEGIN; INSERT INTO main.m VALUES (2); CREATE TABLE aux.t_mine(x INT); INSERT INTO aux.t_mine VALUES (6); COMMIT;"));
            let q = say(int(&c, "SELECT (SELECT sum(x) FROM main.m) + (SELECT sum(x) FROM aux.t_ext) + (SELECT sum(x) FROM aux.t_mine)"));
            let ic = integrity(&c);
            format!("sh={sh} wr={wr} q={q} ic={ic}")
        }
        "brl_attached_aux_orig_write" => {
            let main_db = dir.join("bm.db");
            let aux_db = dir.join("ba.db");
            Connection::open(&main_db)?.execute_batch("CREATE TABLE m(x INT); INSERT INTO m VALUES (1);")?;
            Connection::open(&aux_db)?.execute_batch("CREATE TABLE a0(x INT); INSERT INTO a0 VALUES (10);")?;
            let c = open_uri(&format!("file:{}?vfs=unix", main_db.display()), OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)?;
            c.execute("ATTACH ?1 AS aux", [&format!("file:{}?vfs=unix", aux_db.display())])?;
            let sh = shell(&aux_db, "CREATE TABLE t_ext(x INT); INSERT INTO t_ext VALUES (5);");
            let wr = say_ok(c.execute_batch("BEGIN; INSERT INTO main.m VALUES (2); CREATE TABLE aux.t_mine(x INT); INSERT INTO aux.t_mine VALUES (6); COMMIT;"));
            let q = say(int(&c, "SELECT (SELECT sum(x) FROM main.m) + (SELECT sum(x) FROM aux.t_ext) + (SELECT sum(x) FROM aux.t_mine)"));
            let ic = integrity(&c);
            format!("sh={sh} wr={wr} q={q} ic={ic}")
        }
        "fld_zero_page_sync_off_and_exclusive" => {
            let mut parts = Vec::new();
            for (tag, prag) in [
                ("sync_off", "PRAGMA synchronous=OFF;"),
                ("excl", "PRAGMA locking_mode=EXCLUSIVE;"),
            ] {
                let db = dir.join(format!("zp_{tag}.db"));
                let c = Connection::open(&db)?;
                c.execute_batch(prag)?;
                let b1 = say_ok(c.execute_batch("BEGIN; CREATE TABLE t(x INT); INSERT INTO t VALUES (1); COMMIT;"));
                let q = say(int(&c, "SELECT sum(x) FROM t"));
                let ic = integrity(&c);
                drop(c);
                let c2 = Connection::open(&db)?;
                let q2 = say(int(&c2, "SELECT sum(x) FROM t"));
                parts.push(format!("{tag}:b1={b1},q={q},ic={ic},q2={q2}"));
            }
            parts.join(" ; ")
        }
        "fld_hot_journal_delete_truncate_persist" | "brl_hot_journal_delete_truncate_persist" => {
            let mut parts = Vec::new();
            for mode in ["DELETE", "TRUNCATE", "PERSIST"] {
                let db = dir.join(format!("hj_{mode}.db"));
                fill_table(&db, "committed", 200)?;
                let mut child = spawn_role(
                    &env_bin(),
                    "spill_kill",
                    &[&db.display().to_string(), mode],
                );
                wait_ready(&mut child);
                kill_and_wait(child);
                let c = Connection::open(&db)?;
                let res = say(text(&c, "SELECT count(*) || ':' || min(v) || ':' || max(v) FROM t"));
                let ic = integrity(&c);
                let wr = say_ok(c.execute_batch("INSERT INTO t VALUES (999, 'after', zeroblob(10));"));
                drop(c);
                let c2 = Connection::open(&db)?;
                let cnt2 = say(int(&c2, "SELECT count(*) FROM t"));
                parts.push(format!("{mode}:res={res},ic={ic},wr={wr},cnt2={cnt2}"));
            }
            parts.join(" ; ")
        }
        "fld_wal_zeroed_shm_recovery" | "brl_wal_zeroed_shm_recovery" => {
            let db = dir.join("wz.db");
            fill_table(&db, "base", 100)?;
            let mut child = spawn_role(&env_bin(), "wal_kill", &[&db.display().to_string()]);
            wait_ready(&mut child);
            kill_and_wait(child);
            let shm = beside(&db, "-shm");
            if shm.exists() {
                let mut data = fs::read(&shm).unwrap();
                let n = data.len().min(136);
                data[..n].fill(0);
                fs::write(&shm, &data).unwrap();
            } else {
                fs::write(&shm, vec![0u8; 32768]).unwrap();
            }
            let c = Connection::open(&db)?;
            let cnt = say(int(&c, "SELECT count(*) FROM t"));
            let has_committed = say(int(&c, "SELECT count(*) FROM t WHERE id=999"));
            let has_uncommitted = say(int(&c, "SELECT count(*) FROM t WHERE id=1000"));
            let ic = integrity(&c);
            format!("cnt={cnt} comm={has_committed} uncomm={has_uncommitted} ic={ic}")
        }
        "fld_cp_r_crashed_db_and_rename" => {
            let sub1 = dir.join("src");
            let sub2 = dir.join("dst");
            fs::create_dir_all(&sub1).unwrap();
            fs::create_dir_all(&sub2).unwrap();
            let db1 = sub1.join("a.db");
            fill_table(&db1, "committed", 200)?;
            let mut child = spawn_role(&env_bin(), "spill_kill", &[&db1.display().to_string(), "DELETE"]);
            wait_ready(&mut child);
            kill_and_wait(child);
            let j1 = beside(&db1, "-journal");
            let db2 = sub2.join("b.db");
            let j2 = beside(&db2, "-journal");
            let st = Command::new("cp")
                .arg("-r")
                .arg(&db1)
                .arg(&db2)
                .status()
                .unwrap();
            assert!(st.success());
            let st2 = Command::new("cp")
                .arg("-r")
                .arg(&j1)
                .arg(&j2)
                .status()
                .unwrap();
            assert!(st2.success());
            let db3 = sub2.join("c.db");
            let j3 = beside(&db3, "-journal");
            fs::rename(&db2, &db3).unwrap();
            fs::rename(&j2, &j3).unwrap();
            let c = Connection::open(&db3)?;
            let res = say(text(&c, "SELECT count(*) || ':' || min(v) || ':' || max(v) FROM t"));
            let ic = integrity(&c);
            drop(c);
            format!("res={res} ic={ic} j_left={}", exists_any(&j3))
        }
        "fld_proc_locks_32kb_churn" => {
            let lock_dir = dir.join("locks");
            fs::create_dir_all(&lock_dir).unwrap();
            let holder = spawn_fcntl_holder(&lock_dir, 450, true);
            let db = dir.join("pl.db");
            let c = Connection::open(&db)?;
            let r1 = say_ok(c.execute_batch(
                "CREATE TABLE t(x INT); BEGIN; INSERT INTO t VALUES (1), (2); COMMIT;",
            ));
            let r2 = say(int(&c, "SELECT sum(x) FROM t"));
            let r3 = say_ok(c.execute_batch("PRAGMA journal_mode=WAL; INSERT INTO t VALUES (3);"));
            let r4 = say(int(&c, "SELECT sum(x) FROM t"));
            kill_and_wait(holder);
            format!("r1={r1} r2={r2} r3={r3} r4={r4}")
        }
        "fld_emfile_0page_commit_and_access" | "brl_emfile_0page_commit_and_access" => {
            let db = dir.join("em.db");
            let existing = dir.join("ex.db");
            Connection::open(&existing)?.execute_batch("CREATE TABLE e(x); INSERT INTO e VALUES (9);")?;
            let old = lower_fd_limit(128);
            let held = open_until_emfile();
            let mut held_mut = held;
            // Leave 4 free fds
            for _ in 0..4 {
                held_mut.pop();
            }
            let r_ex = match Connection::open(&existing) {
                Ok(c) => {
                    let q = say(int(&c, "SELECT x FROM e"));
                    drop(c);
                    q
                }
                Err(e) => err_code(&e),
            };
            // Leave 6 free fds
            for _ in 0..2 {
                held_mut.pop();
            }
            let r_new = match Connection::open(&db) {
                Ok(c) => {
                    let w = say_ok(c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);"));
                    let q = say(int(&c, "SELECT x FROM t"));
                    drop(c);
                    format!("w={w},q={q}")
                }
                Err(e) => err_code(&e),
            };
            drop(held_mut);
            restore_fd_limit(old);
            let _ = fs::File::open("/dev/null").map(|f| f.as_raw_fd());
            format!("ex={r_ex} new={r_new}")
        }
        "fld_open_dir_cantopen" => {
            let sub = dir.join("subdir");
            fs::create_dir_all(&sub).unwrap();
            let r_rw = match Connection::open(&sub) {
                Ok(_) => "ok".into(),
                Err(e) => err_code(&e),
            };
            let r_ro = match Connection::open_with_flags(&sub, OpenFlags::SQLITE_OPEN_READ_ONLY) {
                Ok(_) => "ok".into(),
                Err(e) => err_code(&e),
            };
            format!("rw={r_rw} ro={r_ro}")
        }
        "fld_same_proc_wal_two_conns_behind_and_nomutex" => {
            let mut parts = Vec::new();
            for (tag, extra) in [
                ("fullmutex", OpenFlags::SQLITE_OPEN_FULL_MUTEX),
                ("nomutex", OpenFlags::SQLITE_OPEN_NO_MUTEX),
            ] {
                let db = dir.join(format!("bn_{tag}.db"));
                let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | extra;
                let w = Connection::open_with_flags(&db, flags)?;
                w.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; CREATE TABLE t(x INT);")?;
                let r = Connection::open_with_flags(&db, flags)?;
                let mut seen = Vec::new();
                for i in 1..=30 {
                    w.execute("INSERT INTO t VALUES (?1)", [i])?;
                    if i % 10 == 0 {
                        seen.push(say(int(&r, "SELECT sum(x) FROM t")));
                    }
                }
                let ck = say(text(&w, "PRAGMA wal_checkpoint(TRUNCATE)"));
                let fin = say(int(&r, "SELECT count(*) FROM t"));
                parts.push(format!("{tag}:seen=[{}],ck={ck},fin={fin}", seen.join(",")));
            }
            parts.join(" ; ")
        }
        "fld_same_proc_wal_multipage_shm" => {
            let db = dir.join("mpshm.db");
            let w = Connection::open(&db)?;
            w.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; CREATE TABLE t(id INTEGER PRIMARY KEY, pad BLOB);")?;
            let r = Connection::open(&db)?;
            let mut stmt = w.prepare("INSERT INTO t VALUES (?1, zeroblob(300))")?;
            for i in 1..=4500i64 {
                stmt.execute([i])?;
            }
            drop(stmt);
            let shm_len = fs::metadata(beside(&db, "-shm")).map(|m| m.len()).unwrap_or(0);
            let r_cnt = say(int(&r, "SELECT count(*) FROM t"));
            let ck = say(text(&w, "PRAGMA wal_checkpoint(TRUNCATE)"));
            let r_after = say(int(&r, "SELECT count(*) FROM t"));
            format!("shm_gt_32k={} r_cnt={r_cnt} ck={ck} r_after={r_after}", shm_len > 32768)
        }
        "fld_wal_reopen_after_checkpoint_two_conns" => {
            let db = dir.join("wrc.db");
            let c1 = Connection::open(&db)?;
            c1.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(x INT); INSERT INTO t VALUES (1);")?;
            let c2 = Connection::open(&db)?;
            c2.execute_batch("BEGIN; SELECT count(*) FROM t;")?;
            c1.execute_batch("INSERT INTO t VALUES (2);")?;
            drop(c1);
            let c3 = Connection::open(&db)?;
            let ck1 = say(text(&c3, "PRAGMA wal_checkpoint(PASSIVE)"));
            drop(c3);
            let c2_snap = say(int(&c2, "SELECT sum(x) FROM t"));
            c2.execute_batch("COMMIT;")?;
            let c2_w = say_ok(c2.execute_batch("INSERT INTO t VALUES (3);"));
            let c4 = Connection::open(&db)?;
            let c4_q = say(int(&c4, "SELECT sum(x) FROM t"));
            let ic = integrity(&c4);
            format!("ck1={ck1} snap={c2_snap} w={c2_w} q={c4_q} ic={ic}")
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}

fn env_bin() -> String {
    let mode = std::env::var("ENGINE_MODE").unwrap_or_default();
    match mode.as_str() {
        "ox" => std::env::var("OX_BIN").unwrap_or_else(|_| std::env::current_exe().unwrap().display().to_string()),
        "ox_locks" => std::env::var("OX_LOCKS_BIN").unwrap_or_else(|_| std::env::current_exe().unwrap().display().to_string()),
        _ => std::env::var("ORIG_BIN").unwrap_or_else(|_| std::env::current_exe().unwrap().display().to_string()),
    }
}
