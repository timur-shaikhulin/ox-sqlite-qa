use crate::util::*;
use rusqlite::{Connection, OpenFlags, Result};
use std::fs;
use std::os::unix::fs as unix_fs;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

fn uri_unix(p: &Path) -> String {
    format!("file:{}?vfs=unix", p.display())
}

/// Helper for POSIX close() trap: Process B (`ORIG_BIN`) tries BEGIN IMMEDIATE + INSERT + COMMIT
/// with busy_timeout=0 while `conn1` is uncommitted. Returns what Process B saw, then commits `conn1`
/// and lets Process B retry.
fn probe_other_writer(orig_bin: &str, db: &Path) -> String {
    let out = std::process::Command::new(orig_bin)
        .args(["child", "try-write-now", db.to_str().unwrap()])
        .output()
        .expect("run try-write-now");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn probe_other_reader(orig_bin: &str, db: &Path) -> String {
    let out = std::process::Command::new(orig_bin)
        .args(["child", "try-read-now", db.to_str().unwrap()])
        .output()
        .expect("run try-read-now");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub fn run(case: &str, dir: &Path) -> Result<Option<String>> {
    let db = dir.join("app.db");
    let orig_bin = bin_var("ORIG_BIN");
    let ox_bin = bin_var("OX_BIN");
    let locks_bin = bin_var("OX_LOCKS_BIN");

    let out = match case {
        "brl_control_version" => {
            let c = Connection::open_in_memory()?;
            let v: String = text(&c, "SELECT sqlite_version()")?;
            format!("v={v}")
        }

        // ---- POSIX close() lock-drop trap variants ----
        "brl_close_trap_same_path" => {
            fill_table(&db, "init", 10)?;
            let c1 = open_unix(&db)?;
            c1.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (100, 'c1', zeroblob(10));")?;
            let c2 = open_unix(&db)?;
            let r2 = int(&c2, "SELECT count(*) FROM t")?;
            drop(c2);
            let during = probe_other_writer(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let after = probe_other_writer(&orig_bin, &db);
            let c = open_unix(&db)?;
            format!("r2={r2} during={during} after={after} cnt={} chk={}", int(&c, "SELECT count(*) FROM t")?, integrity(&c))
        }

        "brl_close_trap_spilled_same_path" => {
            fill_table(&db, "init", 300)?;
            let c1 = open_unix(&db)?;
            c1.execute_batch("PRAGMA cache_size=5; BEGIN; UPDATE t SET v='c1', b=zeroblob(901);")?;
            let c2 = open_unix(&db)?;
            drop(c2);
            let during_r = probe_other_reader(&orig_bin, &db);
            let during_w = probe_other_writer(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let after_r = probe_other_reader(&orig_bin, &db);
            let c = open_unix(&db)?;
            format!(
                "r={during_r} w={during_w} after={after_r} c1={} chk={}",
                int(&c, "SELECT count(*) FROM t WHERE v='c1'")?,
                integrity(&c)
            )
        }

        "brl_close_trap_spilled_then_conn2_queries" => {
            fill_table(&db, "init", 300)?;
            let c1 = open_unix(&db)?;
            c1.execute_batch("PRAGMA cache_size=5; BEGIN; UPDATE t SET v='c1', b=zeroblob(901);")?;
            let c2 = open_unix(&db)?;
            zero_busy(&c2);
            let q2 = say(int(&c2, "SELECT count(*) FROM t"));
            drop(c2);
            let during_r = probe_other_reader(&orig_bin, &db);
            let during_w = probe_other_writer(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let c = open_unix(&db)?;
            format!("q2={q2} r={during_r} w={during_w} c1={} chk={}", int(&c, "SELECT count(*) FROM t WHERE v='c1'")?, integrity(&c))
        }

        "brl_close_trap_symlink" => {
            fill_table(&db, "init", 10)?;
            let link = dir.join("link.db");
            unix_fs::symlink(&db, &link).unwrap();
            let c1 = open_unix(&db)?;
            c1.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (100, 'c1', zeroblob(10));")?;
            let c2 = open_unix(&link)?;
            let r2 = int(&c2, "SELECT count(*) FROM t")?;
            drop(c2);
            let during = probe_other_writer(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let after = probe_other_writer(&orig_bin, &db);
            format!("r2={r2} during={during} after={after}")
        }

        "brl_close_trap_hardlink" => {
            fill_table(&db, "init", 10)?;
            let hard = dir.join("hard.db");
            fs::hard_link(&db, &hard).unwrap();
            let c1 = open_unix(&db)?;
            c1.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (100, 'c1', zeroblob(10));")?;
            let c2 = open_unix(&hard)?;
            let r2 = int(&c2, "SELECT count(*) FROM t")?;
            drop(c2);
            let during = probe_other_writer(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let after = probe_other_writer(&orig_bin, &db);
            format!("r2={r2} during={during} after={after}")
        }

        "brl_close_trap_readonly" => {
            fill_table(&db, "init", 10)?;
            let c1 = open_unix(&db)?;
            c1.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (100, 'c1', zeroblob(10));")?;
            let c2 = open_ro_unix(&db)?;
            let r2 = int(&c2, "SELECT count(*) FROM t")?;
            drop(c2);
            let during = probe_other_writer(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let after = probe_other_writer(&orig_bin, &db);
            format!("r2={r2} during={during} after={after}")
        }

        "brl_close_trap_attach_mem_unix" => {
            fill_table(&db, "init", 10)?;
            let c1 = open_unix(&db)?;
            c1.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (100, 'c1', zeroblob(10));")?;
            let c2 = Connection::open_in_memory()?;
            c2.execute("ATTACH ?1 AS a", [uri_unix(&db)])?;
            let r2 = int(&c2, "SELECT count(*) FROM a.t")?;
            c2.execute_batch("DETACH a")?;
            drop(c2);
            let during = probe_other_writer(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let after = probe_other_writer(&orig_bin, &db);
            format!("r2={r2} during={during} after={after}")
        }

        "brl_close_trap_attach_mem_default" => {
            fill_table(&db, "init", 10)?;
            let c1 = open_unix(&db)?;
            c1.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (100, 'c1', zeroblob(10));")?;
            let c2 = Connection::open_in_memory()?;
            c2.execute("ATTACH ?1 AS a", [db.to_str().unwrap()])?;
            let r2 = int(&c2, "SELECT count(*) FROM a.t")?;
            c2.execute_batch("DETACH a")?;
            drop(c2);
            let during = probe_other_writer(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let after = probe_other_writer(&orig_bin, &db);
            format!("r2={r2} during={during} after={after}")
        }

        "brl_close_trap_ro_first_shared_lock" => {
            fill_table(&db, "init", 10)?;
            let c1 = open_ro_unix(&db)?;
            c1.execute_batch("BEGIN;")?;
            let r1 = int(&c1, "SELECT count(*) FROM t")?;
            let c2 = open_unix(&db)?;
            let r2 = int(&c2, "SELECT count(*) FROM t")?;
            drop(c2);
            let during = probe_other_writer(&orig_bin, &db);
            let r1_again = int(&c1, "SELECT count(*) FROM t")?;
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let after = probe_other_writer(&orig_bin, &db);
            format!("r1={r1} r2={r2} during={during} r1a={r1_again} after={after}")
        }

        "brl_close_trap_ro_hold_then_rw_drop" => {
            fill_table(&db, "init", 10)?;
            let c1 = open_ro_unix(&db)?;
            c1.execute_batch("BEGIN;")?;
            let r1 = int(&c1, "SELECT count(*) FROM t")?;
            let c2 = open_unix(&db)?;
            let r2 = int(&c2, "SELECT count(*) FROM t")?;
            drop(c2);
            let during_orig = probe_other_writer(&orig_bin, &db);
            let during_locks = probe_other_writer(&locks_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let after = probe_other_writer(&orig_bin, &db);
            format!("r1={r1} r2={r2} orig={during_orig} locks={during_locks} after={after}")
        }

        "brl_close_trap_rw_then_ro_same_proc" => {
            fill_table(&db, "init", 10)?;
            let c1 = open_unix(&db)?;
            c1.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (100, 'c1', zeroblob(10));")?;
            let c2 = open_ro_unix(&db)?;
            let r2 = int(&c2, "SELECT count(*) FROM t")?;
            let during1 = probe_other_writer(&orig_bin, &db);
            drop(c2);
            let during2 = probe_other_writer(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let after = probe_other_writer(&orig_bin, &db);
            format!("r2={r2} d1={during1} d2={during2} after={after}")
        }

        "brl_close_trap_spilled_symlink_no_query" => {
            fill_table(&db, "init", 300)?;
            let link = dir.join("link.db");
            unix_fs::symlink(&db, &link).unwrap();
            let c1 = open_unix(&db)?;
            c1.execute_batch("PRAGMA cache_size=5; BEGIN; UPDATE t SET v='c1', b=zeroblob(901);")?;
            let c2 = open_unix(&link)?;
            drop(c2);
            let during_r = probe_other_reader(&orig_bin, &db);
            let during_w = probe_other_writer(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            format!("r={during_r} w={during_w}")
        }

        "brl_close_trap_two_writers_one_drops" => {
            fill_table(&db, "init", 10)?;
            let c1 = open_unix(&db)?;
            c1.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (100, 'c1', zeroblob(10));")?;
            let c2 = open_unix(&db)?;
            zero_busy(&c2);
            let e2 = say_ok(c2.execute_batch("BEGIN IMMEDIATE;"));
            drop(c2);
            let during = probe_other_writer(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let after = probe_other_writer(&orig_bin, &db);
            format!("e2={e2} during={during} after={after}")
        }

        // ---- Multi-process interop between ox_locks (vfs=unix) and orig ----
        "brl_interop_delete_concurrent_writers"
        | "brl_interop_truncate_concurrent_writers"
        | "brl_interop_persist_concurrent_writers" => {
            let mode = if case.contains("truncate") {
                "TRUNCATE"
            } else if case.contains("persist") {
                "PERSIST"
            } else {
                "DELETE"
            };
            {
                let c = Connection::open(&db)?;
                c.pragma_update(None, "journal_mode", mode)?;
                c.execute_batch("CREATE TABLE t(who TEXT, seq INTEGER, b BLOB);")?;
            }
            let mut ch1 = spawn_role(&locks_bin, "batch-writer", &[db.to_str().unwrap(), "locks", "1"]);
            let mut ch2 = spawn_role(&orig_bin, "batch-writer", &[db.to_str().unwrap(), "orig", "41"]);
            let s1 = ch1.wait().unwrap();
            let s2 = ch2.wait().unwrap();
            let c = open_unix(&db)?;
            format!(
                "s1={} s2={} cnt={} sum={} chk={}",
                s1.success(),
                s2.success(),
                int(&c, "SELECT count(*) FROM t")?,
                int(&c, "SELECT sum(seq) FROM t")?,
                integrity(&c)
            )
        }

        "brl_interop_shared_blocks_orig_writer" => {
            fill_table(&db, "init", 10)?;
            let c1 = open_unix(&db)?;
            c1.execute_batch("BEGIN;")?;
            let n1 = int(&c1, "SELECT count(*) FROM t")?;
            let during = probe_other_writer(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let after = probe_other_writer(&orig_bin, &db);
            let c = open_unix(&db)?;
            format!("n1={n1} during={during} after={after} cnt={}", int(&c, "SELECT count(*) FROM t")?)
        }

        "brl_interop_orig_shared_blocks_ox_locks" => {
            fill_table(&db, "init", 10)?;
            let mut ch = spawn_role(&orig_bin, "hold-shared", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            let c = open_unix(&db)?;
            zero_busy(&c);
            let during = say_ok(c.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (100, 'l', zeroblob(10)); COMMIT;"));
            let _ = c.execute_batch("ROLLBACK;");
            send_line(&mut ch, "go");
            assert!(ch.wait().unwrap().success());
            let after = say_ok(c.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (100, 'l', zeroblob(10)); COMMIT;"));
            format!("during={during} after={after} cnt={}", int(&c, "SELECT count(*) FROM t")?)
        }

        "brl_interop_spilled_blocks_orig_reader" => {
            fill_table(&db, "init", 300)?;
            let c1 = open_unix(&db)?;
            c1.execute_batch("PRAGMA cache_size=5; BEGIN; UPDATE t SET v='c1', b=zeroblob(901);")?;
            let during = probe_other_reader(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let after = probe_other_reader(&orig_bin, &db);
            format!("during={during} after={after}")
        }

        "brl_interop_orig_spilled_blocks_ox_locks_reader" => {
            fill_table(&db, "init", 300)?;
            let mut ch = spawn_role(&orig_bin, "hold-spilled", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            let c = open_unix(&db)?;
            zero_busy(&c);
            let during = say(int(&c, "SELECT count(*) FROM t"));
            send_line(&mut ch, "go");
            assert!(ch.wait().unwrap().success());
            let after = say(int(&c, "SELECT count(*) FROM t WHERE v='spilled'"));
            format!("during={during} after={after}")
        }

        "brl_interop_exclusive_both_directions" => {
            fill_table(&db, "init", 10)?;
            let c1 = open_unix(&db)?;
            c1.execute_batch("BEGIN EXCLUSIVE; INSERT INTO t VALUES (100, 'x', zeroblob(10));")?;
            let d1 = probe_other_reader(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let mut ch = spawn_role(&orig_bin, "hold-exclusive", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            let c2 = open_unix(&db)?;
            zero_busy(&c2);
            let d2 = say(int(&c2, "SELECT count(*) FROM t"));
            send_line(&mut ch, "go");
            assert!(ch.wait().unwrap().success());
            let a2 = say(int(&c2, "SELECT count(*) FROM t"));
            format!("d1={d1} d2={d2} a2={a2}")
        }

        "brl_interop_orig_shell_turns" => {
            let mut parts = Vec::new();
            for mode in ["DELETE", "TRUNCATE", "PERSIST"] {
                let p = dir.join(format!("{mode}.db"));
                {
                    let c = open_unix(&p)?;
                    c.pragma_update(None, "journal_mode", mode)?;
                    c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);")?;
                }
                let s1 = shell(&p, "INSERT INTO t VALUES (2); SELECT count(*) FROM t;");
                {
                    let c = open_unix(&p)?;
                    c.execute_batch("INSERT INTO t VALUES (3); VACUUM;")?;
                }
                let s2 = shell(&p, "SELECT count(*) || ',' || sum(x) FROM t; PRAGMA integrity_check;");
                parts.push(format!("{mode}:{s1}/{s2}"));
            }
            parts.join(" ")
        }

        "brl_interop_ro_allows_concurrent_orig_read" => {
            fill_table(&db, "init", 10)?;
            let c1 = open_ro_unix(&db)?;
            c1.execute_batch("BEGIN;")?;
            let r1 = int(&c1, "SELECT count(*) FROM t")?;
            let r2 = probe_other_reader(&orig_bin, &db);
            c1.execute_batch("COMMIT;")?;
            format!("r1={r1} r2={r2}")
        }

        "brl_interop_default_excl_blocks_orig" => {
            fill_table(&db, "init", 10)?;
            let c = Connection::open_with_flags_and_vfs(
                &db,
                OpenFlags::default(),
                if std::env::var("ENGINE_MODE").as_deref() == Ok("orig") { "unix-excl" } else { "unix-excl" },
            )?;
            let n = int(&c, "SELECT count(*) FROM t")?;
            let during = probe_other_reader(&orig_bin, &db);
            drop(c);
            let after = probe_other_reader(&orig_bin, &db);
            format!("n={n} during={during} after={after}")
        }

        "brl_interop_vacuum_after_orig_writes" => {
            fill_table(&db, "init", 200)?;
            let s1 = shell(&db, "DELETE FROM t WHERE id > 50; SELECT count(*) FROM t;");
            {
                let c = open_unix(&db)?;
                c.execute_batch("VACUUM; INSERT INTO t VALUES (999, 'v', zeroblob(100));")?;
            }
            let s2 = shell(&db, "SELECT count(*) FROM t; PRAGMA integrity_check;");
            format!("s1={s1} s2={s2}")
        }

        // ---- Crash & cross-build handoff ----
        "brl_crash_ox_locks_recovered_by_orig_delete"
        | "brl_crash_ox_locks_recovered_by_orig_truncate"
        | "brl_crash_ox_locks_recovered_by_orig_persist" => {
            let mode = if case.contains("truncate") {
                "TRUNCATE"
            } else if case.contains("persist") {
                "PERSIST"
            } else {
                "DELETE"
            };
            fill_table(&db, "committed", 300)?;
            {
                let c = open_unix(&db)?;
                c.pragma_update(None, "journal_mode", mode)?;
            }
            let mut ch = spawn_role(&locks_bin, "spill-unix-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let s = shell(&db, "SELECT count(*) FROM t WHERE v='committed'; SELECT count(*) FROM t WHERE v='never'; PRAGMA integrity_check;");
            let j_exists = exists_any(&beside(&db, "-journal"));
            format!("s={s} j_exists={j_exists}")
        }

        "brl_crash_orig_recovered_by_ox_locks_rw" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&orig_bin, "spill-unix-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = open_unix(&db)?;
            let good = int(&c, "SELECT count(*) FROM t WHERE v='committed'")?;
            let bad = int(&c, "SELECT count(*) FROM t WHERE v='never'")?;
            let chk = integrity(&c);
            c.execute("INSERT INTO t VALUES (999, 'after', zeroblob(10))", [])?;
            drop(c);
            format!("good={good} bad={bad} chk={chk} j_exists={}", exists_any(&beside(&db, "-journal")))
        }

        "brl_crash_orig_recovered_by_ox_locks_ro" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&orig_bin, "spill-unix-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let before = fs::read(&db).unwrap();
            let ro = open_ro_unix(&db)?;
            let r_ro = say(int(&ro, "SELECT count(*) FROM t"));
            drop(ro);
            let same_bytes = before == fs::read(&db).unwrap();
            let j_kept = exists_any(&beside(&db, "-journal"));
            let rw = open_unix(&db)?;
            let good = int(&rw, "SELECT count(*) FROM t WHERE v='committed'")?;
            let chk = integrity(&rw);
            format!("ro={r_ro} same={same_bytes} j_kept={j_kept} good={good} chk={chk}")
        }

        "brl_handoff_ox_clean_close_all_modes_to_ox_locks" => {
            let mut out = Vec::new();
            for mode in ["DELETE", "TRUNCATE", "PERSIST", "WAL"] {
                let p = dir.join(format!("{mode}.db"));
                let st = spawn_role(&ox_bin, "create-in-mode", &[p.to_str().unwrap(), mode])
                    .wait()
                    .unwrap();
                assert!(st.success());
                let c = open_unix(&p)?;
                c.execute("INSERT INTO t VALUES (2)", [])?;
                out.push(format!("{mode}:{}:{}", int(&c, "SELECT sum(x) FROM t")?, integrity(&c)));
            }
            out.join(" ")
        }

        "brl_handoff_ox_exit_without_close_to_ox_locks" => {
            fill_table(&db, "init", 50)?;
            let st = spawn_role(&ox_bin, "open-read-exit", &[db.to_str().unwrap()])
                .wait()
                .unwrap();
            assert!(st.success());
            let c = open_unix(&db)?;
            let n = int(&c, "SELECT count(*) FROM t")?;
            c.execute("INSERT INTO t VALUES (999, 'new', zeroblob(10))", [])?;
            drop(c);
            let s = shell(&db, "SELECT count(*) FROM t; PRAGMA integrity_check;");
            format!("n={n} j={} shell={s}", exists_any(&beside(&db, "-journal")))
        }

        "brl_handoff_ox_sigkill_spilled_to_ox_locks" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&ox_bin, "spill-default-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = open_unix(&db)?;
            let good = int(&c, "SELECT count(*) FROM t WHERE v='committed'")?;
            let bad = int(&c, "SELECT count(*) FROM t WHERE v='never'")?;
            let chk = integrity(&c);
            c.execute("INSERT INTO t VALUES (999, 'ok', zeroblob(10))", [])?;
            drop(c);
            let j_left = exists_any(&beside(&db, "-journal"));
            format!("good={good} bad={bad} chk={chk} j_left={j_left}")
        }

        "brl_handoff_ox_sigkill_spilled_ro_then_rw_ox_locks" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&ox_bin, "spill-default-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let before = fs::read(&db).unwrap();
            let ro = open_ro_unix(&db)?;
            let r_ro = say(int(&ro, "SELECT count(*) FROM t"));
            drop(ro);
            let same_bytes = before == fs::read(&db).unwrap();
            let j_kept = exists_any(&beside(&db, "-journal"));
            let rw = open_unix(&db)?;
            let good = int(&rw, "SELECT count(*) FROM t WHERE v='committed'")?;
            let bad = int(&rw, "SELECT count(*) FROM t WHERE v='never'")?;
            let chk = integrity(&rw);
            format!("ro={r_ro} same={same_bytes} j_kept={j_kept} good={good} bad={bad} chk={chk}")
        }

        "brl_handoff_ox_sigkill_persist_cold_to_ox_locks" => {
            fill_table(&db, "committed", 50)?;
            let mut ch = spawn_role(&ox_bin, "persist-commit-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = open_unix(&db)?;
            c.execute("INSERT INTO t VALUES (999, 'after', zeroblob(10))", [])?;
            let cnt = int(&c, "SELECT count(*) FROM t")?;
            let chk = integrity(&c);
            drop(c);
            format!("cnt={cnt} chk={chk}")
        }

        "brl_handoff_ox_sigkill_wal_to_ox_locks" => {
            fill_table(&db, "init", 20)?;
            let mut ch = spawn_role(&ox_bin, "wal-commit-then-uncommitted-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = open_unix(&db)?;
            let cnt = int(&c, "SELECT count(*) FROM t")?;
            let chk = integrity(&c);
            c.execute("INSERT INTO t VALUES (999, 'after', zeroblob(10))", [])?;
            let cnt2 = int(&c, "SELECT count(*) FROM t")?;
            drop(c);
            format!("cnt={cnt} cnt2={cnt2} chk={chk}")
        }

        "brl_handoff_ox_locks_wal_clean_to_orig" => {
            fill_table(&db, "init", 10)?;
            let st1 = spawn_role(&locks_bin, "wal-add-rows-close", &[db.to_str().unwrap(), "100", "5"])
                .wait()
                .unwrap();
            assert!(st1.success());
            let st2 = spawn_role(&orig_bin, "wal-add-rows-close", &[db.to_str().unwrap(), "200", "5"])
                .wait()
                .unwrap();
            assert!(st2.success());
            let c = Connection::open(&db)?;
            format!("cnt={} chk={}", int(&c, "SELECT count(*) FROM t")?, integrity(&c))
        }

        "brl_handoff_ox_sigkill_0223_link_to_ox_locks" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&ox_bin, "spill-default-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            make_0223_hot_state(&db);
            let c = open_unix(&db)?;
            let good = int(&c, "SELECT count(*) FROM t WHERE v='committed'")?;
            let bad = int(&c, "SELECT count(*) FROM t WHERE v='never'")?;
            let chk = integrity(&c);
            c.execute("INSERT INTO t VALUES (999, 'after', zeroblob(10))", [])?;
            drop(c);
            format!(
                "good={good} bad={bad} chk={chk} j={} oxj={}",
                exists_any(&beside(&db, "-journal")),
                exists_any(&beside(&db, "-journal-ox"))
            )
        }

        "brl_long_name_247_interop" => {
            let long_db = dir.join("b".repeat(247));
            fill_table(&long_db, "init", 10)?;
            let c = open_unix(&long_db)?;
            c.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (99, 'l', zeroblob(10));")?;
            let busy = probe_other_writer(&orig_bin, &long_db);
            c.execute_batch("COMMIT;")?;
            drop(c);
            let ok = probe_other_writer(&orig_bin, &long_db);
            let c = open_unix(&long_db)?;
            format!("busy={busy} ok={ok} cnt={}", int(&c, "SELECT count(*) FROM t")?)
        }

        "brl_attach_spilled_sigkill_ox_locks_recovered_by_orig" => {
            let a = dir.join("a.db");
            let b = dir.join("b.db");
            fill_table(&a, "a_ok", 250)?;
            fill_table(&b, "b_ok", 250)?;
            let mut ch = spawn_role(&locks_bin, "attach-spill-unix-wait", &[a.to_str().unwrap(), b.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let sa = shell(&a, "SELECT count(*) FROM t WHERE v='a_ok'; SELECT count(*) FROM t WHERE v='never'; PRAGMA integrity_check;");
            let sb = shell(&b, "SELECT count(*) FROM t WHERE v='b_ok'; SELECT count(*) FROM t WHERE v='never'; PRAGMA integrity_check;");
            format!("sa={sa} sb={sb} ja={} jb={}", exists_any(&beside(&a, "-journal")), exists_any(&beside(&b, "-journal")))
        }

        "brl_interop_locking_mode_exclusive_and_normal" => {
            fill_table(&db, "init", 10)?;
            let c = open_unix(&db)?;
            c.execute_batch("PRAGMA locking_mode=EXCLUSIVE; INSERT INTO t VALUES (100, 'ex', zeroblob(10));")?;
            let during = probe_other_reader(&orig_bin, &db);
            c.execute_batch("PRAGMA locking_mode=NORMAL; SELECT count(*) FROM t;")?;
            let after = probe_other_writer(&orig_bin, &db);
            drop(c);
            format!("during={during} after={after}")
        }

        "brl_interop_hardlink_orig_writer_blocked" => {
            fill_table(&db, "init", 10)?;
            let hard = dir.join("hard.db");
            fs::hard_link(&db, &hard).unwrap();
            let c = open_unix(&db)?;
            c.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (100, 'a', zeroblob(10));")?;
            let during = probe_other_writer(&orig_bin, &hard);
            c.execute_batch("COMMIT;")?;
            drop(c);
            let after = probe_other_writer(&orig_bin, &hard);
            format!("during={during} after={after}")
        }

        "brl_interop_wal_sigkill_ox_locks_recovered_by_orig" => {
            fill_table(&db, "init", 20)?;
            let mut ch = spawn_role(&locks_bin, "wal-commit-then-uncommitted-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let s = shell(&db, "SELECT count(*) FROM t; PRAGMA integrity_check;");
            format!("s={s}")
        }

        "brl_interop_wal_sigkill_orig_recovered_by_ox_locks" => {
            fill_table(&db, "init", 20)?;
            let mut ch = spawn_role(&orig_bin, "wal-commit-then-uncommitted-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = Connection::open(&db)?;
            let cnt = int(&c, "SELECT count(*) FROM t")?;
            let chk = integrity(&c);
            c.execute("INSERT INTO t VALUES (999, 'ok', zeroblob(10))", [])?;
            let cnt2 = int(&c, "SELECT count(*) FROM t")?;
            format!("cnt={cnt} cnt2={cnt2} chk={chk}")
        }

        "brl_interop_rw_close_while_ro_holds_shared" => {
            fill_table(&db, "init", 10)?;
            let c1 = open_unix(&db)?;
            c1.execute_batch("BEGIN;")?;
            let _ = int(&c1, "SELECT count(*) FROM t")?;
            let c2 = open_ro_unix(&db)?;
            c2.execute_batch("BEGIN;")?;
            let _ = int(&c2, "SELECT count(*) FROM t")?;
            c1.execute_batch("COMMIT;")?;
            drop(c1);
            let c3 = open_unix(&db)?;
            zero_busy(&c3);
            let during = say_ok(c3.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (999, 'c3', zeroblob(10)); COMMIT;"));
            let _ = c3.execute_batch("ROLLBACK;");
            c2.execute_batch("COMMIT;")?;
            drop(c2);
            let after = say_ok(c3.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (999, 'c3', zeroblob(10)); COMMIT;"));
            format!("during={during} after={after} cnt={}", int(&c3, "SELECT count(*) FROM t")?)
        }

        "brl_handoff_ox_linked_jrn_sigkill_to_ox_locks" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&orig_bin, "spill-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let st = spawn_role(&ox_bin, "open-read-exit", &[db.to_str().unwrap()])
                .wait()
                .unwrap();
            assert!(st.success());
            let c = open_unix(&db)?;
            let good = int(&c, "SELECT count(*) FROM t WHERE v='committed'")?;
            c.execute("INSERT INTO t VALUES (999, 'ok', zeroblob(10))", [])?;
            let chk = integrity(&c);
            drop(c);
            let leftover = fs::read_dir(dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| {
                    let s = e.file_name().to_string_lossy().into_owned();
                    s.contains("jrn") || s.contains("-journal")
                })
                .count();
            format!("good={good} chk={chk} leftover={leftover}")
        }

        "brl_wal_inproc_attach_and_ro" => {
            fill_table(&db, "init", 20)?;
            let c1 = Connection::open(&db)?;
            c1.pragma_update(None, "journal_mode", "WAL")?;
            let c2 = open_ro(&db)?;
            let c3 = Connection::open_in_memory()?;
            c3.execute("ATTACH ?1 AS a", [db.to_str().unwrap()])?;
            c1.execute("INSERT INTO t VALUES (500, 'w1', zeroblob(10))", [])?;
            let r2 = int(&c2, "SELECT count(*) FROM t")?;
            c3.execute("INSERT INTO a.t VALUES (501, 'w3', zeroblob(10))", [])?;
            c1.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
            let r3 = int(&c3, "SELECT count(*) FROM a.t")?;
            c3.execute_batch("DETACH a")?;
            drop((c1, c2, c3));
            let s = shell(&db, "SELECT count(*) FROM t; PRAGMA integrity_check;");
            format!("r2={r2} r3={r3} s={s}")
        }

        _ => return Ok(None),
    };
    let _ = sleep(Duration::ZERO);
    Ok(Some(out))
}

pub fn run_child(role: &str, args: &[String]) -> Option<()> {
    match role {
        "try-write-now" => {
            let db = Path::new(&args[0]);
            let c = open_unix(db).unwrap();
            zero_busy(&c);
            let r = say_ok(c.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (999, 'other', zeroblob(10)); COMMIT;"));
            println!("{r}");
            Some(())
        }
        "try-read-now" => {
            let db = Path::new(&args[0]);
            let c = open_unix(db).unwrap();
            zero_busy(&c);
            let r = say(int(&c, "SELECT count(*) FROM t"));
            println!("{r}");
            Some(())
        }
        "batch-writer" => {
            let db = Path::new(&args[0]);
            let who = &args[1];
            let start: i64 = args[2].parse().unwrap();
            let c = open_unix(db).unwrap();
            wait_busy(&c, 5000);
            for i in 0..40 {
                c.execute("INSERT INTO t VALUES (?1, ?2, zeroblob(100))", (who, start + i)).unwrap();
                if i == 10 {
                    c.execute_batch("BEGIN; INSERT INTO t VALUES ('rb', -1, zeroblob(50)); ROLLBACK;").unwrap();
                }
                if i == 25 {
                    c.execute_batch("SAVEPOINT s1; INSERT INTO t VALUES ('sp', -2, zeroblob(50)); ROLLBACK TO s1; RELEASE s1;").unwrap();
                }
            }
            Some(())
        }
        "hold-shared" => {
            let db = Path::new(&args[0]);
            let c = open_unix(db).unwrap();
            c.execute_batch("BEGIN;").unwrap();
            let _ = int(&c, "SELECT count(*) FROM t").unwrap();
            println!("READY");
            std::io::stdin().read_line(&mut String::new()).unwrap();
            c.execute_batch("COMMIT;").unwrap();
            Some(())
        }
        "hold-spilled" => {
            let db = Path::new(&args[0]);
            let c = open_unix(db).unwrap();
            c.execute_batch("PRAGMA cache_size=5; BEGIN; UPDATE t SET v='spilled', b=zeroblob(901);").unwrap();
            println!("READY");
            std::io::stdin().read_line(&mut String::new()).unwrap();
            c.execute_batch("COMMIT;").unwrap();
            Some(())
        }
        "hold-exclusive" => {
            let db = Path::new(&args[0]);
            let c = open_unix(db).unwrap();
            c.execute_batch("BEGIN EXCLUSIVE; INSERT INTO t VALUES (999, 'ex', zeroblob(10));").unwrap();
            println!("READY");
            std::io::stdin().read_line(&mut String::new()).unwrap();
            c.execute_batch("COMMIT;").unwrap();
            Some(())
        }
        "spill-unix-wait" => {
            let db = Path::new(&args[0]);
            let c = open_unix(db).unwrap();
            c.execute_batch("PRAGMA cache_size=5; BEGIN; UPDATE t SET v='never', b=zeroblob(902);").unwrap();
            println!("READY");
            sleep(Duration::from_secs(60));
            Some(())
        }
        "spill-default-wait" => {
            let db = Path::new(&args[0]);
            let c = Connection::open(db).unwrap();
            c.execute_batch("PRAGMA cache_size=5; BEGIN; UPDATE t SET v='never', b=zeroblob(902);").unwrap();
            println!("READY");
            sleep(Duration::from_secs(60));
            Some(())
        }
        "attach-spill-unix-wait" => {
            let a = Path::new(&args[0]);
            let b = Path::new(&args[1]);
            let c = open_unix(a).unwrap();
            c.execute("ATTACH ?1 AS b", [uri_unix(b)]).unwrap();
            c.execute_batch(
                "PRAGMA main.cache_size=5; PRAGMA b.cache_size=5;
                 BEGIN;
                 UPDATE main.t SET v='never', b=zeroblob(902);
                 UPDATE b.t SET v='never', b=zeroblob(902);",
            ).unwrap();
            println!("READY");
            sleep(Duration::from_secs(60));
            Some(())
        }
        "create-in-mode" => {
            let db = Path::new(&args[0]);
            let mode = &args[1];
            let c = Connection::open(db).unwrap();
            c.pragma_update(None, "journal_mode", mode).unwrap();
            c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);").unwrap();
            Some(())
        }
        "open-read-exit" => {
            let db = Path::new(&args[0]);
            let c = Connection::open(db).unwrap();
            let _ = int(&c, "SELECT count(*) FROM t").unwrap();
            std::mem::forget(c);
            std::process::exit(0);
        }
        "persist-commit-wait" => {
            let db = Path::new(&args[0]);
            let c = Connection::open(db).unwrap();
            c.pragma_update(None, "journal_mode", "PERSIST").unwrap();
            c.execute("INSERT INTO t VALUES (500, 'persisted', zeroblob(10))", []).unwrap();
            println!("READY");
            sleep(Duration::from_secs(60));
            Some(())
        }
        "wal-commit-then-uncommitted-wait" => {
            let db = Path::new(&args[0]);
            let c = Connection::open(db).unwrap();
            c.pragma_update(None, "journal_mode", "WAL").unwrap();
            c.execute_batch(
                "PRAGMA wal_autocheckpoint=0;
                 INSERT INTO t VALUES (500, 'wal_ok', zeroblob(100));
                 BEGIN;
                 INSERT INTO t VALUES (501, 'wal_uncommitted', zeroblob(100));",
            ).unwrap();
            println!("READY");
            sleep(Duration::from_secs(60));
            Some(())
        }
        "wal-add-rows-close" => {
            let db = Path::new(&args[0]);
            let base: i64 = args[1].parse().unwrap();
            let count: i64 = args[2].parse().unwrap();
            let c = Connection::open(db).unwrap();
            c.pragma_update(None, "journal_mode", "WAL").unwrap();
            for i in 0..count {
                c.execute("INSERT INTO t VALUES (?1, 'w', zeroblob(20))", [base + i]).unwrap();
            }
            Some(())
        }
        _ => None,
    }
}
