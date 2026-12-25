use crate::util::*;
use rusqlite::{Connection, Result};
use std::fs::{self, File};
use std::os::unix::fs as unix_fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

pub const CASES: &[&str] = &[
    // Group 1: byte_range_locks (orig vs ox_locks)
    "brl_proc_locks_out_of_fds_and_interop",
    "brl_out_of_fds_0_left_select_and_insert",
    "brl_interop_wal_rollback_and_checkpoint",
    "brl_interop_delete_truncate_persist_turns",
    // Group 2: default folder locking & posix (orig vs ox)
    "fld_proc_locks_many_locks_over_16k",
    "fld_proc_locks_churning_while_locked",
    "fld_wal_rollback_spilled_then_remove_guard_and_reopen",
    "fld_wal_savepoint_rollback_to_after_spill",
    "fld_wal_rollback_then_sigkill_then_c_recovers",
    "fld_c_crash_hot_journal_ox_delete_select_then_update_kill",
    "fld_c_crash_hot_journal_ox_truncate_select_then_update_kill",
    "fld_c_crash_hot_journal_ox_persist_select_then_update_kill",
    "fld_c_crash_hot_journal_ox_switch_to_persist_select_kill",
    "fld_c_crash_hot_journal_ox_two_conns_inproc_kill",
    "fld_c_crash_hot_journal_ox_ro_then_rw",
    "fld_c_cold_journal_persist_ox_ro_and_rw_kill",
    "fld_c_crash_hot_journal_mode_0400",
    "fld_umask_0077_write_close_umask_0022_ro_and_unix",
    "fld_rename_parent_dir_while_open_and_commit",
    "fld_out_of_fds_temp_store_file_vacuum_and_update",
    "fld_out_of_fds_open_then_select_0_left_writable_dir",
    "fld_out_of_fds_ro_dir_0555_open_and_query",
    "fld_out_of_fds_ro_dir_0555_open_existing_conn_write",
    "fld_out_of_fds_new_and_existing_no_busy_wait",
    "fld_out_of_fds_with_proc_locks_nonempty",
    "fld_out_of_fds_wal_checkpoint_truncate",
    "fld_vfs_unix_turns_with_c_all_modes",
    "fld_vfs_unix_spilled_rollback_and_sigkill",
    "fld_ro_file_0444_in_writable_dir_rw_and_ro",
    "fld_writable_file_0644_in_ro_dir_0555_rw_and_ro",
    "fld_attach_two_dbs_same_dir_spilled_sigkill_both",
    "fld_wal_to_delete_transition_then_c_opens",
    "fld_symlink_db_across_dirs_spilled_sigkill",
];

fn orig_bin() -> String {
    bin_var("ORIG_BIN")
}

fn target_bin() -> String {
    let mode = std::env::var("ENGINE_MODE").unwrap_or_default();
    match mode.as_str() {
        "ox" => bin_var("OX_BIN"),
        "ox_locks" => bin_var("OX_LOCKS_BIN"),
        _ => orig_bin(),
    }
}

pub fn run_child(role: &str, args: &[&str]) -> Option<()> {
    match role {
        "spill_hold" => {
            // args: db_path mode tag
            let db = Path::new(args[0]);
            let mode = args[1];
            let tag = args[2];
            let c = Connection::open(db).unwrap();
            c.query_row(&format!("PRAGMA journal_mode={mode}"), [], |_| Ok(())).unwrap();
            c.execute_batch(
                &format!(
                    "PRAGMA cache_size=5;
                     BEGIN IMMEDIATE;
                     WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<=250)
                     UPDATE t SET v='{tag}', b=zeroblob(900) WHERE id<=250;"
                ),
            )
            .unwrap();
            println!("READY");
            let mut s = String::new();
            let _ = std::io::stdin().read_line(&mut s);
            Some(())
        }
        "select_then_spill_hold" => {
            // args: db_path mode tag
            let db = Path::new(args[0]);
            let mode = args[1];
            let tag = args[2];
            let c = Connection::open(db).unwrap();
            c.query_row(&format!("PRAGMA journal_mode={mode}"), [], |_| Ok(())).unwrap();
            let cnt = int(&c, "SELECT count(*) FROM t").unwrap();
            assert!(cnt > 0);
            c.execute_batch(&format!(
                "PRAGMA cache_size=5;
                 BEGIN IMMEDIATE;
                 UPDATE t SET v='{tag}', b=zeroblob(910) WHERE id<=250;"
            ))
            .unwrap();
            println!("READY");
            let mut s = String::new();
            let _ = std::io::stdin().read_line(&mut s);
            Some(())
        }
        "switch_persist_select_spill_hold" => {
            let db = Path::new(args[0]);
            let c = Connection::open(db).unwrap();
            c.query_row("PRAGMA journal_mode=PERSIST", [], |_| Ok(())).unwrap();
            let _ = int(&c, "SELECT count(*) FROM t").unwrap();
            c.execute_batch(
                "PRAGMA cache_size=5;
                 BEGIN IMMEDIATE;
                 UPDATE t SET v='swp', b=zeroblob(910) WHERE id<=250;",
            )
            .unwrap();
            println!("READY");
            let mut s = String::new();
            let _ = std::io::stdin().read_line(&mut s);
            Some(())
        }
        "two_conns_spill_hold" => {
            let db = Path::new(args[0]);
            let c1 = Connection::open(db).unwrap();
            let c2 = Connection::open(db).unwrap();
            let _ = int(&c1, "SELECT count(*) FROM t").unwrap();
            let _ = int(&c2, "SELECT count(*) FROM t").unwrap();
            drop(c1);
            c2.execute_batch(
                "PRAGMA cache_size=5;
                 BEGIN IMMEDIATE;
                 UPDATE t SET v='two', b=zeroblob(910) WHERE id<=250;",
            )
            .unwrap();
            println!("READY");
            let mut s = String::new();
            let _ = std::io::stdin().read_line(&mut s);
            Some(())
        }
        "wal_rollback_then_spill_hold" => {
            let db = Path::new(args[0]);
            let c = Connection::open(db).unwrap();
            c.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(())).unwrap();
            c.execute_batch(
                "PRAGMA cache_size=5;
                 BEGIN;
                 WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<=250)
                 INSERT INTO t SELECT 1000+i, 'rb', zeroblob(3000) FROM n;
                 ROLLBACK;
                 BEGIN;
                 INSERT INTO t VALUES(9999, 'uncommitted', zeroblob(4000));
                 UPDATE t SET v='killed' WHERE id<=20;",
            )
            .unwrap();
            println!("READY");
            let mut s = String::new();
            let _ = std::io::stdin().read_line(&mut s);
            Some(())
        }
        "vfs_unix_rollback_then_spill_hold" => {
            let db = Path::new(args[0]);
            let c = open_unix(db).unwrap();
            c.execute_batch(
                "PRAGMA cache_size=5;
                 BEGIN;
                 UPDATE t SET v='rb', b=zeroblob(910) WHERE id<=250;
                 ROLLBACK;
                 BEGIN IMMEDIATE;
                 UPDATE t SET v='ukill', b=zeroblob(920) WHERE id<=250;",
            )
            .unwrap();
            println!("READY");
            let mut s = String::new();
            let _ = std::io::stdin().read_line(&mut s);
            Some(())
        }
        "attach_spill_hold" => {
            let db_a = Path::new(args[0]);
            let db_b = Path::new(args[1]);
            let c = Connection::open(db_a).unwrap();
            c.execute(&format!("ATTACH '{}' AS b", db_b.display()), []).unwrap();
            c.execute_batch(
                "PRAGMA cache_size=5;
                 BEGIN IMMEDIATE;
                 UPDATE main.t SET v='akill', b=zeroblob(910) WHERE id<=250;
                 UPDATE b.t SET v='bkill', b=zeroblob(910) WHERE id<=250;",
            )
            .unwrap();
            println!("READY");
            let mut s = String::new();
            let _ = std::io::stdin().read_line(&mut s);
            Some(())
        }
        "orig_hold_lock" => {
            // args: db_path mode (SHARED or EXCLUSIVE)
            let db = Path::new(args[0]);
            let mode = args[1];
            let c = Connection::open(db).unwrap();
            if mode == "EXCLUSIVE" {
                c.execute_batch("BEGIN EXCLUSIVE").unwrap();
            } else {
                c.execute_batch("BEGIN; SELECT count(*) FROM t;").unwrap();
            }
            println!("READY");
            let mut line = String::new();
            let _ = std::io::stdin().read_line(&mut line);
            let _ = c.execute_batch("COMMIT");
            println!("DONE");
            Some(())
        }
        "out_of_fds_ro_dir_probe" => {
            // args: db_path left_fds
            let db = Path::new(args[0]);
            let left: usize = args[1].parse().unwrap();
            let mut full = Vec::new();
            while let Ok(f) = File::open("/dev/null") {
                full.push(f);
            }
            full.truncate(full.len().saturating_sub(left));
            let res = match Connection::open(db) {
                Ok(c) => {
                    let q = say(int(&c, "SELECT count(*) FROM t"));
                    let w = say_ok(c.execute_batch("INSERT INTO t VALUES(99, 'x', x'00')"));
                    format!("open:ok q={q} w={w}")
                }
                Err(e) => format!("open:{}", err_code(&e)),
            };
            drop(full);
            println!("{res}");
            Some(())
        }
        _ => None,
    }
}

fn c_crash_hot_journal(dir: &Path, name: &str, mode: &str) -> Result<String> {
    let db = dir.join(format!("{name}.db"));
    fill_table(&db, "init", 300)?;
    let mut c = spawn_role(&orig_bin(), "spill_hold", &[db.to_str().unwrap(), mode, "c_kill"]);
    wait_ready(&mut c);
    kill_and_wait(c);
    std::thread::sleep(Duration::from_millis(50));
    Ok(db.to_str().unwrap().to_string())
}

pub fn run(case: &str, dir: &Path) -> Result<Option<String>> {
    let out = match case {
        "brl_proc_locks_out_of_fds_and_interop" => {
            let db = dir.join("brl.db");
            fill_table(&db, "init", 50)?;
            let ldir = dir.join("locks");
            fs::create_dir_all(&ldir).unwrap();
            let mut holder = spawn_fcntl_holder(&ldir, 120, false);
            let mut c_orig = spawn_role(&orig_bin(), "orig_hold_lock", &[db.to_str().unwrap(), "EXCLUSIVE"]);
            wait_ready(&mut c_orig);

            let c = Connection::open(&db)?;
            c.busy_timeout(Duration::ZERO)?;
            let r_busy = say_ok(c.execute_batch("BEGIN IMMEDIATE"));
            let r_read = say(int(&c, "SELECT count(*) FROM t"));

            send_line(&mut c_orig, "go");
            let _ = read_line(&mut c_orig);
            let _ = c_orig.wait();

            let mut full = Vec::new();
            while let Ok(f) = File::open("/dev/null") {
                full.push(f);
            }
            full.truncate(full.len().saturating_sub(2));
            let r_lowfd = say_ok(c.execute_batch("INSERT INTO t VALUES(999, 'a', x'01')"));
            drop(full);
            let r_after = say_ok(c.execute_batch("INSERT INTO t VALUES(9999, 'a', x'01')"));
            drop(c);
            let _ = holder.stdin.take();
            let _ = holder.wait();
            format!("busy={r_busy} read={r_read} low={r_lowfd} after={r_after} c={}", shell(&db, "SELECT count(*) FROM t; PRAGMA integrity_check;"))
        }
        "brl_out_of_fds_0_left_select_and_insert" => {
            let db = dir.join("brl0.db");
            fill_table(&db, "init", 10)?;
            let c = Connection::open(&db)?;
            let mut full = Vec::new();
            while let Ok(f) = File::open("/dev/null") {
                full.push(f);
            }
            let q0 = say(int(&c, "SELECT count(*) FROM t"));
            let w0 = say_ok(c.execute_batch("INSERT INTO t VALUES(999, 'x', x'01')"));
            drop(full);
            let q1 = int(&c, "SELECT count(*) FROM t")?;
            format!("q0={q0} w0={w0} q1={q1}")
        }
        "brl_interop_wal_rollback_and_checkpoint" => {
            let db = dir.join("bwal.db");
            let c = Connection::open(&db)?;
            c.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
            c.execute_batch(
                "PRAGMA cache_size=5;
                 CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);
                 BEGIN;
                 WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<=250)
                 INSERT INTO t SELECT i, zeroblob(3000) FROM n;
                 ROLLBACK;
                 INSERT INTO t VALUES(1, x'cafe');",
            )?;
            drop(c);
            let sh = shell(&db, "SELECT count(*), hex(b) FROM t; PRAGMA integrity_check;");
            format!("sh={sh}")
        }
        "brl_interop_delete_truncate_persist_turns" => {
            let mut res = Vec::new();
            for mode in ["DELETE", "TRUNCATE", "PERSIST"] {
                let db = dir.join(format!("t_{mode}.db"));
                fill_table(&db, "a", 20)?;
                let c = open_unix(&db)?;
                c.query_row(&format!("PRAGMA journal_mode={mode}"), [], |_| Ok(()))?;
                c.execute("INSERT INTO t VALUES(100, 'ox1', x'01')", [])?;
                let sh1 = shell(&db, "INSERT INTO t VALUES(101, 'c1', x'02'); SELECT count(*) FROM t;");
                c.execute("INSERT INTO t VALUES(102, 'ox2', x'03')", [])?;
                let sh2 = shell(&db, "SELECT count(*) FROM t; PRAGMA integrity_check;");
                res.push(format!("{mode}:{sh1}:{sh2}"));
            }
            res.join(" ")
        }
        "fld_proc_locks_many_locks_over_16k" => {
            let db = dir.join("pl.db");
            fill_table(&db, "init", 20)?;
            let ldir = dir.join("locks");
            fs::create_dir_all(&ldir).unwrap();
            let mut holder = spawn_fcntl_holder(&ldir, 180, false);
            let mut orig = spawn_role(&orig_bin(), "orig_hold_lock", &[db.to_str().unwrap(), "EXCLUSIVE"]);
            wait_ready(&mut orig);

            let c = Connection::open(&db)?;
            c.busy_timeout(Duration::ZERO)?;
            let w_while = say_ok(c.execute_batch("BEGIN IMMEDIATE"));
            drop(c);

            send_line(&mut orig, "go");
            let _ = read_line(&mut orig);
            let _ = orig.wait();

            let c2 = Connection::open(&db)?;
            c2.busy_timeout(Duration::ZERO)?;
            let w_after = say_ok(c2.execute_batch("INSERT INTO t VALUES(99, 'ok', x'01')"));
            drop(c2);
            let _ = holder.stdin.take();
            let _ = holder.wait();
            format!("while={w_while} after={w_after} c={}", shell(&db, "SELECT count(*) FROM t;"))
        }
        "fld_proc_locks_churning_while_locked" => {
            let db = dir.join("plc.db");
            fill_table(&db, "init", 20)?;
            let ldir = dir.join("locks");
            fs::create_dir_all(&ldir).unwrap();
            let mut holder = spawn_fcntl_holder(&ldir, 150, true);
            let mut orig = spawn_role(&orig_bin(), "orig_hold_lock", &[db.to_str().unwrap(), "EXCLUSIVE"]);
            wait_ready(&mut orig);

            let c = Connection::open(&db)?;
            c.busy_timeout(Duration::ZERO)?;
            let r1 = say(int(&c, "SELECT count(*) FROM t"));
            let w1 = say_ok(c.execute_batch("BEGIN IMMEDIATE"));
            drop(c);

            send_line(&mut orig, "go");
            let _ = read_line(&mut orig);
            let _ = orig.wait();

            let c2 = Connection::open(&db)?;
            let r2 = say(int(&c2, "SELECT count(*) FROM t"));
            drop(c2);
            let _ = holder.stdin.take();
            let _ = holder.wait();
            format!("r1={r1} w1={w1} r2={r2}")
        }
        "fld_wal_rollback_spilled_then_remove_guard_and_reopen" => {
            let db = dir.join("wal_rb.db");
            let c = Connection::open(&db)?;
            c.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
            c.execute_batch("PRAGMA cache_size=5; CREATE TABLE t(x); INSERT INTO t VALUES(1);")?;
            for _ in 0..3 {
                c.execute_batch(
                    "BEGIN;
                     WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<=250)
                     INSERT INTO t SELECT zeroblob(3000) FROM n;
                     ROLLBACK;",
                )?;
                let jrn = beside(&db, "-journal");
                if fs::symlink_metadata(&jrn).is_ok_and(|m| m.is_dir()) {
                    let _ = fs::remove_dir(&jrn);
                }
                c.execute("INSERT INTO t VALUES(2)", [])?;
            }
            drop(c);
            let sh = shell(&db, "SELECT count(*) FROM t; PRAGMA integrity_check;");
            format!("sh={sh}")
        }
        "fld_wal_savepoint_rollback_to_after_spill" => {
            let db = dir.join("wal_sp.db");
            let c = Connection::open(&db)?;
            c.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
            c.execute_batch(
                "PRAGMA cache_size=5;
                 CREATE TABLE t(x);
                 INSERT INTO t VALUES(10);
                 BEGIN;
                 SAVEPOINT s1;
                 WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<=250)
                 INSERT INTO t SELECT zeroblob(3000) FROM n;
                 ROLLBACK TO s1;
                 INSERT INTO t VALUES(20);
                 COMMIT;",
            )?;
            drop(c);
            let sh = shell(&db, "SELECT sum(x), count(*) FROM t; PRAGMA integrity_check;");
            format!("sh={sh}")
        }
        "fld_wal_rollback_then_sigkill_then_c_recovers" => {
            let db = dir.join("wal_kill.db");
            fill_table(&db, "init", 50)?;
            let mut ch = spawn_role(&target_bin(), "wal_rollback_then_spill_hold", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = Connection::open(&db)?;
            let ox_r = format!("{}:{}", int(&c, "SELECT count(*) FROM t")?, integrity(&c));
            drop(c);
            let sh = shell(&db, "SELECT count(*), min(v), max(v) FROM t; PRAGMA integrity_check;");
            format!("ox={ox_r} sh={sh}")
        }
        "fld_c_crash_hot_journal_ox_delete_select_then_update_kill"
        | "fld_c_crash_hot_journal_ox_truncate_select_then_update_kill"
        | "fld_c_crash_hot_journal_ox_persist_select_then_update_kill" => {
            let mode = if case.contains("delete") {
                "DELETE"
            } else if case.contains("truncate") {
                "TRUNCATE"
            } else {
                "PERSIST"
            };
            let db_s = c_crash_hot_journal(dir, mode, mode)?;
            let db = Path::new(&db_s);
            let mut ch = spawn_role(&target_bin(), "select_then_spill_hold", &[&db_s, mode, "oxkill"]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = Connection::open(db)?;
            let cnt = int(&c, "SELECT count(*) FROM t")?;
            let uniq = text(&c, "SELECT group_concat(DISTINCT v) FROM t")?;
            let ic = integrity(&c);
            drop(c);
            let sh = shell(db, "SELECT count(*), group_concat(DISTINCT v) FROM t; PRAGMA integrity_check;");
            format!("ox=({cnt},{uniq},{ic}) sh={sh}")
        }
        "fld_c_crash_hot_journal_ox_switch_to_persist_select_kill" => {
            let db_s = c_crash_hot_journal(dir, "swp", "DELETE")?;
            let db = Path::new(&db_s);
            let mut ch = spawn_role(&target_bin(), "switch_persist_select_spill_hold", &[&db_s]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = Connection::open(db)?;
            let ox_r = format!("{}:{}:{}", int(&c, "SELECT count(*) FROM t")?, text(&c, "SELECT group_concat(DISTINCT v) FROM t")?, integrity(&c));
            drop(c);
            let sh = shell(db, "SELECT count(*), group_concat(DISTINCT v) FROM t; PRAGMA integrity_check;");
            format!("ox={ox_r} sh={sh}")
        }
        "fld_c_crash_hot_journal_ox_two_conns_inproc_kill" => {
            let db_s = c_crash_hot_journal(dir, "two", "DELETE")?;
            let db = Path::new(&db_s);
            let mut ch = spawn_role(&target_bin(), "two_conns_spill_hold", &[&db_s]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = Connection::open(db)?;
            let ox_r = format!("{}:{}:{}", int(&c, "SELECT count(*) FROM t")?, text(&c, "SELECT group_concat(DISTINCT v) FROM t")?, integrity(&c));
            drop(c);
            let sh = shell(db, "SELECT count(*), group_concat(DISTINCT v) FROM t; PRAGMA integrity_check;");
            format!("ox={ox_r} sh={sh}")
        }
        "fld_c_crash_hot_journal_ox_ro_then_rw" => {
            let db_s = c_crash_hot_journal(dir, "rorw", "DELETE")?;
            let db = Path::new(&db_s);
            let cro = open_ro(db)?;
            let r_ro = say(text(&cro, "SELECT group_concat(DISTINCT v) FROM t"));
            drop(cro);
            let crw = Connection::open(db)?;
            let r_rw = say(text(&crw, "SELECT group_concat(DISTINCT v) FROM t"));
            let w_rw = say_ok(crw.execute_batch("INSERT INTO t VALUES(999, 'after', x'01')"));
            let ic = integrity(&crw);
            format!("ro={r_ro} rw={r_rw} w={w_rw} ic={ic}")
        }
        "fld_c_cold_journal_persist_ox_ro_and_rw_kill" => {
            let db = dir.join("cold_p.db");
            fill_table(&db, "init", 300)?;
            let _ = shell(&db, "PRAGMA journal_mode=PERSIST; INSERT INTO t VALUES(301, 'c1', x'01');");
            let cro = open_ro(&db)?;
            let cnt_ro = int(&cro, "SELECT count(*) FROM t")?;
            drop(cro);
            let mut ch = spawn_role(&target_bin(), "select_then_spill_hold", &[db.to_str().unwrap(), "PERSIST", "oxkill"]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = Connection::open(&db)?;
            let ox_r = format!("{}:{}:{}", int(&c, "SELECT count(*) FROM t")?, text(&c, "SELECT group_concat(DISTINCT v) FROM t")?, integrity(&c));
            drop(c);
            let sh = shell(&db, "SELECT count(*), group_concat(DISTINCT v) FROM t; PRAGMA integrity_check;");
            format!("ro={cnt_ro} ox={ox_r} sh={sh}")
        }
        "fld_c_crash_hot_journal_mode_0400" => {
            let db_s = c_crash_hot_journal(dir, "j0400", "DELETE")?;
            let db = Path::new(&db_s);
            let jrn = beside(db, "-journal");
            fs::set_permissions(&jrn, fs::Permissions::from_mode(0o400)).unwrap();
            let c = Connection::open(db)?;
            let r = say(text(&c, "SELECT group_concat(DISTINCT v) FROM t"));
            let w = say_ok(c.execute_batch("INSERT INTO t VALUES(999, 'new', x'01')"));
            let ic = integrity(&c);
            format!("r={r} w={w} ic={ic}")
        }
        "fld_umask_0077_write_close_umask_0022_ro_and_unix" => {
            let db = dir.join("umask.db");
            let sh = std::process::Command::new("bash")
                .arg("-c")
                .arg(format!(
                    "umask 077 && {} -batch '{}' \"CREATE TABLE t(x); INSERT INTO t VALUES(1);\"",
                    std::env::var("ORIG_SQLITE3").unwrap(),
                    db.display()
                ))
                .output()
                .unwrap();
            assert!(sh.status.success());
            let c1 = Connection::open(&db)?;
            c1.execute("INSERT INTO t VALUES(2)", [])?;
            drop(c1);
            let cro = open_ro(&db)?;
            let v1 = int(&cro, "SELECT sum(x) FROM t")?;
            drop(cro);
            let cux = open_unix(&db)?;
            cux.execute("INSERT INTO t VALUES(3)", [])?;
            let v2 = int(&cux, "SELECT sum(x) FROM t")?;
            format!("v1={v1} v2={v2}")
        }
        "fld_rename_parent_dir_while_open_and_commit" => {
            let d1 = dir.join("d1");
            let d2 = dir.join("d2");
            fs::create_dir_all(&d1).unwrap();
            let db1 = d1.join("a.db");
            fill_table(&db1, "init", 10)?;
            let c = Connection::open(&db1)?;
            c.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES(100, 'mv', x'01');")?;
            fs::rename(&d1, &d2).unwrap();
            let cm = say_ok(c.execute_batch("COMMIT"));
            let cnt1 = say(int(&c, "SELECT count(*) FROM t"));
            drop(c);
            let c2 = Connection::open(d2.join("a.db"))?;
            let cnt2 = int(&c2, "SELECT count(*) FROM t")?;
            format!("cm={cm} cnt1={cnt1} cnt2={cnt2}")
        }
        "fld_out_of_fds_temp_store_file_vacuum_and_update" => {
            let db = dir.join("tmpfd.db");
            fill_table(&db, "init", 1000)?;
            let c = Connection::open(&db)?;
            c.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
            c.execute_batch("PRAGMA temp_store=FILE; PRAGMA cache_size=10; CREATE UNIQUE INDEX idx_b ON t(id, v);")?;
            let mut full = Vec::new();
            while let Ok(f) = File::open("/dev/null") {
                full.push(f);
            }
            let r_vac = say_ok(c.execute_batch("VACUUM"));
            let r_upd = say_ok(c.execute_batch("BEGIN; UPDATE t SET v='upd';"));
            drop(full);
            let r_rb = say_ok(c.execute_batch("ROLLBACK"));
            let r_ok = say_ok(c.execute_batch("UPDATE t SET v='ok'; VACUUM;"));
            let ic = integrity(&c);
            format!("vac={r_vac} upd={r_upd} rb={r_rb} ok={r_ok} ic={ic}")
        }
        "fld_out_of_fds_open_then_select_0_left_writable_dir" => {
            let db = dir.join("wr0.db");
            fill_table(&db, "init", 10)?;
            let c = Connection::open(&db)?;
            let mut full = Vec::new();
            while let Ok(f) = File::open("/dev/null") {
                full.push(f);
            }
            let q0 = say(int(&c, "SELECT count(*) FROM t"));
            drop(full);
            let q1 = int(&c, "SELECT count(*) FROM t")?;
            format!("q0={q0} q1={q1}")
        }
        "fld_out_of_fds_ro_dir_0555_open_and_query" => {
            let sub = dir.join("rodir");
            fs::create_dir_all(&sub).unwrap();
            let db = sub.join("a.db");
            fill_table(&db, "init", 10)?;
            fs::set_permissions(&sub, fs::Permissions::from_mode(0o555)).unwrap();
            let mut out = Vec::new();
            for left in [0, 1, 2, 3, 5] {
                let o = std::process::Command::new(target_bin())
                    .arg("child")
                    .arg("out_of_fds_ro_dir_probe")
                    .arg(&db)
                    .arg(left.to_string())
                    .output()
                    .unwrap();
                let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                out.push(format!("{left}:{s}"));
            }
            fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();
            out.join(" ")
        }
        "fld_out_of_fds_ro_dir_0555_open_existing_conn_write" => {
            let sub = dir.join("rodir2");
            fs::create_dir_all(&sub).unwrap();
            let db = sub.join("a.db");
            fill_table(&db, "init", 10)?;
            fs::set_permissions(&sub, fs::Permissions::from_mode(0o555)).unwrap();
            let c = Connection::open(&db)?;
            let mut full = Vec::new();
            while let Ok(f) = File::open("/dev/null") {
                full.push(f);
            }
            let mut out = Vec::new();
            for left in [0, 1, 2] {
                full.truncate(full.len().saturating_sub(if left == 0 { 0 } else { 1 }));
                let q = say(int(&c, "SELECT count(*) FROM t"));
                let w = say_ok(c.execute_batch("INSERT INTO t VALUES(99, 'x', x'00')"));
                out.push(format!("{left}:q={q},w={w}"));
            }
            drop(full);
            drop(c);
            fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();
            out.join(" ")
        }
        "fld_out_of_fds_new_and_existing_no_busy_wait" => {
            let mut out = Vec::new();
            for mode in ["delete", "wal"] {
                let db1 = dir.join(format!("ex_{mode}.db"));
                fill_table(&db1, "init", 10)?;
                let c_ex = Connection::open(&db1)?;
                c_ex.query_row(&format!("PRAGMA journal_mode={mode}"), [], |_| Ok(()))?;
                let mut full = Vec::new();
                while let Ok(f) = File::open("/dev/null") {
                    full.push(f);
                }
                let db2 = dir.join(format!("new_{mode}.db"));
                let r_new = match Connection::open(&db2) {
                    Ok(c) => say_ok(c.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES(1);")),
                    Err(e) => err_code(&e),
                };
                drop(full);
                let r_ex = say_ok(c_ex.execute_batch("INSERT INTO t VALUES(999, 'after', x'01')"));
                out.push(format!("{mode}:new={r_new}:ex={r_ex}"));
            }
            out.join(" ")
        }
        "fld_out_of_fds_with_proc_locks_nonempty" => {
            let db = dir.join("plfd.db");
            fill_table(&db, "init", 10)?;
            let ldir = dir.join("locks");
            fs::create_dir_all(&ldir).unwrap();
            let mut holder = spawn_fcntl_holder(&ldir, 120, false);
            let mut full = Vec::new();
            while let Ok(f) = File::open("/dev/null") {
                full.push(f);
            }
            full.truncate(full.len().saturating_sub(1));
            let r1 = match Connection::open(&db) {
                Ok(c) => say(int(&c, "SELECT count(*) FROM t")),
                Err(e) => err_code(&e),
            };
            drop(full);
            let c2 = Connection::open(&db)?;
            let r2 = int(&c2, "SELECT count(*) FROM t")?;
            let _ = holder.stdin.take();
            let _ = holder.wait();
            format!("r1={r1} r2={r2}")
        }
        "fld_out_of_fds_wal_checkpoint_truncate" => {
            let db = dir.join("ckpt.db");
            let c = Connection::open(&db)?;
            c.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
            c.execute_batch("PRAGMA wal_autocheckpoint=0; CREATE TABLE t(a, b);")?;
            c.execute("INSERT INTO t VALUES(1, zeroblob(4000))", [])?;
            let mut full = Vec::new();
            while let Ok(f) = File::open("/dev/null") {
                full.push(f);
            }
            let r1 = say(c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))).map(|t| format!("{t:?}")));
            drop(full);
            let r2 = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)));
            let ic = integrity(&c);
            format!("r1={r1} r2={r2:?} ic={ic}")
        }
        "fld_vfs_unix_turns_with_c_all_modes" => {
            let mut res = Vec::new();
            for mode in ["DELETE", "TRUNCATE", "PERSIST", "MEMORY", "OFF"] {
                let db = dir.join(format!("ux_{mode}.db"));
                fill_table(&db, "a", 10)?;
                let c = open_unix(&db)?;
                c.query_row(&format!("PRAGMA journal_mode={mode}"), [], |_| Ok(()))?;
                for i in 1..=3 {
                    c.execute("INSERT INTO t VALUES(?1, 'ox', x'01')", [100 + i])?;
                    let _ = shell(&db, &format!("INSERT INTO t VALUES({}, 'c', x'02');", 200 + i));
                }
                let cnt = int(&c, "SELECT count(*) FROM t")?;
                let ic = integrity(&c);
                res.push(format!("{mode}:{cnt}:{ic}"));
            }
            res.join(" ")
        }
        "fld_vfs_unix_spilled_rollback_and_sigkill" => {
            let db = dir.join("ux_kill.db");
            fill_table(&db, "init", 300)?;
            let mut ch = spawn_role(&target_bin(), "vfs_unix_rollback_then_spill_hold", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = open_unix(&db)?;
            let ox_r = format!("{}:{}:{}", int(&c, "SELECT count(*) FROM t")?, text(&c, "SELECT group_concat(DISTINCT v) FROM t")?, integrity(&c));
            drop(c);
            let sh = shell(&db, "SELECT count(*), group_concat(DISTINCT v) FROM t; PRAGMA integrity_check;");
            format!("ox={ox_r} sh={sh}")
        }
        "fld_ro_file_0444_in_writable_dir_rw_and_ro" => {
            let db = dir.join("rofile.db");
            fill_table(&db, "init", 10)?;
            fs::set_permissions(&db, fs::Permissions::from_mode(0o444)).unwrap();
            let c1 = Connection::open(&db)?;
            let q1 = say(int(&c1, "SELECT count(*) FROM t"));
            let w1 = say_ok(c1.execute_batch("INSERT INTO t VALUES(99, 'x', x'01')"));
            drop(c1);
            let c2 = open_ro(&db)?;
            let q2 = say(int(&c2, "SELECT count(*) FROM t"));
            let w2 = say_ok(c2.execute_batch("INSERT INTO t VALUES(99, 'x', x'01')"));
            drop(c2);
            fs::set_permissions(&db, fs::Permissions::from_mode(0o644)).unwrap();
            format!("rw=({q1},{w1}) ro=({q2},{w2})")
        }
        "fld_writable_file_0644_in_ro_dir_0555_rw_and_ro" => {
            let sub = dir.join("rodir3");
            fs::create_dir_all(&sub).unwrap();
            let db = sub.join("a.db");
            fill_table(&db, "init", 10)?;
            fs::set_permissions(&sub, fs::Permissions::from_mode(0o555)).unwrap();
            let c1 = Connection::open(&db)?;
            let q1 = say(int(&c1, "SELECT count(*) FROM t"));
            let w1 = say_ok(c1.execute_batch("INSERT INTO t VALUES(99, 'x', x'01')"));
            drop(c1);
            let c2 = open_ro(&db)?;
            let q2 = say(int(&c2, "SELECT count(*) FROM t"));
            drop(c2);
            fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();
            format!("rw=({q1},{w1}) ro={q2}")
        }
        "fld_attach_two_dbs_same_dir_spilled_sigkill_both" => {
            let dba = dir.join("a.db");
            let dbb = dir.join("b.db");
            fill_table(&dba, "ainit", 300)?;
            fill_table(&dbb, "binit", 300)?;
            let mut ch = spawn_role(&target_bin(), "attach_spill_hold", &[dba.to_str().unwrap(), dbb.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let ca = Connection::open(&dba)?;
            let cb = Connection::open(&dbb)?;
            let ra = format!("{}:{}:{}", int(&ca, "SELECT count(*) FROM t")?, text(&ca, "SELECT group_concat(DISTINCT v) FROM t")?, integrity(&ca));
            let rb = format!("{}:{}:{}", int(&cb, "SELECT count(*) FROM t")?, text(&cb, "SELECT group_concat(DISTINCT v) FROM t")?, integrity(&cb));
            drop((ca, cb));
            let sha = shell(&dba, "SELECT count(*), group_concat(DISTINCT v) FROM t; PRAGMA integrity_check;");
            let shb = shell(&dbb, "SELECT count(*), group_concat(DISTINCT v) FROM t; PRAGMA integrity_check;");
            format!("a=({ra}|{sha}) b=({rb}|{shb})")
        }
        "fld_wal_to_delete_transition_then_c_opens" => {
            let db = dir.join("w2d.db");
            let c = Connection::open(&db)?;
            c.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
            c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES(1),(2);")?;
            let jm = text(&c, "PRAGMA journal_mode=DELETE")?;
            c.execute("INSERT INTO t VALUES(3)", [])?;
            drop(c);
            let sh = shell(&db, "SELECT sum(x) FROM t; PRAGMA journal_mode; PRAGMA integrity_check;");
            format!("jm={jm} sh={sh} wal={} shm={}", exists_any(&beside(&db, "-wal")), exists_any(&beside(&db, "-shm")))
        }
        "fld_symlink_db_across_dirs_spilled_sigkill" => {
            let sub = dir.join("real");
            fs::create_dir_all(&sub).unwrap();
            let real = sub.join("real.db");
            let link = dir.join("link.db");
            fill_table(&real, "init", 300)?;
            unix_fs::symlink(&real, &link).unwrap();
            let mut ch = spawn_role(&target_bin(), "spill_hold", &[link.to_str().unwrap(), "DELETE", "symkill"]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = Connection::open(&link)?;
            let ox_r = format!("{}:{}:{}", int(&c, "SELECT count(*) FROM t")?, text(&c, "SELECT group_concat(DISTINCT v) FROM t")?, integrity(&c));
            drop(c);
            let sh1 = shell(&link, "SELECT count(*), group_concat(DISTINCT v) FROM t; PRAGMA integrity_check;");
            let sh2 = shell(&real, "SELECT count(*), group_concat(DISTINCT v) FROM t; PRAGMA integrity_check;");
            format!("ox={ox_r} sh1={sh1} sh2={sh2}")
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}
