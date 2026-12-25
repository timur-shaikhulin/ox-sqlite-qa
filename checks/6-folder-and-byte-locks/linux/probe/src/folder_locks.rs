use crate::util::*;
use rusqlite::{Connection, Result};
use std::fs;
use std::os::unix::fs as unix_fs;
use std::path::Path;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn run(case: &str, dir: &Path) -> Result<Option<String>> {
    let db = dir.join("app.db");
    let orig_bin = bin_var("ORIG_BIN");
    let self_bin = std::env::current_exe().unwrap().display().to_string();

    let out = match case {
        // ---- Multi-database ATTACH commit, rollback, savepoints & SIGKILL recovery ----
        "fld_attach_commit_rollback_spilled" => {
            let a = dir.join("a.db");
            let b = dir.join("b.db");
            fill_table(&a, "a0", 250)?;
            fill_table(&b, "b0", 250)?;
            let c = Connection::open(&a)?;
            c.execute("ATTACH ?1 AS b", [b.to_str().unwrap()])?;
            c.execute_batch(
                "PRAGMA main.cache_size=5; PRAGMA b.cache_size=5;
                 BEGIN;
                 UPDATE main.t SET v='a1', b=zeroblob(901);
                 UPDATE b.t SET v='b1', b=zeroblob(901);
                 COMMIT;
                 BEGIN;
                 UPDATE main.t SET v='a2', b=zeroblob(902);
                 UPDATE b.t SET v='b2', b=zeroblob(902);
                 ROLLBACK;",
            )?;
            drop(c);
            let ca = Connection::open(&a)?;
            let cb = Connection::open(&b)?;
            let a1 = int(&ca, "SELECT count(*) FROM t WHERE v='a1'")?;
            let b1 = int(&cb, "SELECT count(*) FROM t WHERE v='b1'")?;
            let chka = integrity(&ca);
            let chkb = integrity(&cb);
            drop((ca, cb));
            format!(
                "a1={a1} b1={b1} chka={chka} chkb={chkb} ja={} jb={}",
                exists_any(&beside(&a, "-journal")),
                exists_any(&beside(&b, "-journal")),
            )
        }

        "fld_attach_savepoint_partial_rollback" => {
            let a = dir.join("a.db");
            let b = dir.join("b.db");
            fill_table(&a, "a0", 250)?;
            fill_table(&b, "b0", 250)?;
            let c = Connection::open(&a)?;
            c.execute("ATTACH ?1 AS b", [b.to_str().unwrap()])?;
            c.execute_batch(
                "PRAGMA main.cache_size=5; PRAGMA b.cache_size=5;
                 BEGIN;
                 UPDATE main.t SET v='a1', b=zeroblob(901);
                 SAVEPOINT s1;
                 UPDATE main.t SET v='a2', b=zeroblob(902);
                 UPDATE b.t SET v='b2', b=zeroblob(902);
                 ROLLBACK TO s1;
                 UPDATE b.t SET v='b1', b=zeroblob(901);
                 COMMIT;",
            )?;
            drop(c);
            let ca = Connection::open(&a)?;
            let cb = Connection::open(&b)?;
            format!(
                "a1={} b1={} chka={} chkb={}",
                int(&ca, "SELECT count(*) FROM t WHERE v='a1'")?,
                int(&cb, "SELECT count(*) FROM t WHERE v='b1'")?,
                integrity(&ca),
                integrity(&cb),
            )
        }

        "fld_attach_sigkill_spilled_both_reopen_together" => {
            let a = dir.join("a.db");
            let b = dir.join("b.db");
            fill_table(&a, "a_ok", 250)?;
            fill_table(&b, "b_ok", 250)?;
            let mut ch = spawn_role(&self_bin, "attach-spill-wait", &[a.to_str().unwrap(), b.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = Connection::open(&a)?;
            c.execute("ATTACH ?1 AS b", [b.to_str().unwrap()])?;
            let ga = int(&c, "SELECT count(*) FROM main.t WHERE v='a_ok'")?;
            let gb = int(&c, "SELECT count(*) FROM b.t WHERE v='b_ok'")?;
            let chka = text(&c, "PRAGMA main.integrity_check")?;
            let chkb = text(&c, "PRAGMA b.integrity_check")?;
            c.execute_batch("DETACH b")?;
            drop(c);
            format!(
                "ga={ga} gb={gb} chka={chka} chkb={chkb} ja={} jb={}",
                exists_any(&beside(&a, "-journal")),
                exists_any(&beside(&b, "-journal")),
            )
        }

        "fld_attach_sigkill_spilled_reopen_a_then_b_separate"
        | "fld_attach_sigkill_spilled_reopen_b_then_a_separate" => {
            let a = dir.join("a.db");
            let b = dir.join("b.db");
            fill_table(&a, "a_ok", 250)?;
            fill_table(&b, "b_ok", 250)?;
            let mut ch = spawn_role(&self_bin, "attach-spill-wait", &[a.to_str().unwrap(), b.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let (first, second) = if case.contains("a_then_b") { (&a, &b) } else { (&b, &a) };
            let c1 = Connection::open(first)?;
            let cnt1 = int(&c1, "SELECT count(*) FROM t")?;
            let c2 = Connection::open(second)?;
            let cnt2 = int(&c2, "SELECT count(*) FROM t")?;
            let chk1 = integrity(&c1);
            let chk2 = integrity(&c2);
            drop((c1, c2));
            format!(
                "cnt1={cnt1} cnt2={cnt2} chk1={chk1} chk2={chk2} ja={} jb={}",
                exists_any(&beside(&a, "-journal")),
                exists_any(&beside(&b, "-journal")),
            )
        }

        "fld_attach_sigkill_spilled_reopen_a_close_then_b" => {
            let a = dir.join("a.db");
            let b = dir.join("b.db");
            fill_table(&a, "a_ok", 250)?;
            fill_table(&b, "b_ok", 250)?;
            let mut ch = spawn_role(&self_bin, "attach-spill-wait", &[a.to_str().unwrap(), b.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let ca = Connection::open(&a)?;
            let cnta = int(&ca, "SELECT count(*) FROM t WHERE v='a_ok'")?;
            let chka = integrity(&ca);
            drop(ca);
            let cb = Connection::open(&b)?;
            let cntb = int(&cb, "SELECT count(*) FROM t WHERE v='b_ok'")?;
            let chkb = integrity(&cb);
            drop(cb);
            format!(
                "cnta={cnta} cntb={cntb} chka={chka} chkb={chkb} ja={} jb={}",
                exists_any(&beside(&a, "-journal")),
                exists_any(&beside(&b, "-journal")),
            )
        }

        "fld_attach_sigkill_three_dbs_spilled" => {
            let a = dir.join("a.db");
            let b = dir.join("b.db");
            let c = dir.join("c.db");
            fill_table(&a, "a_ok", 200)?;
            fill_table(&b, "b_ok", 200)?;
            fill_table(&c, "c_ok", 200)?;
            let mut ch = spawn_role(
                &self_bin,
                "attach3-spill-wait",
                &[a.to_str().unwrap(), b.to_str().unwrap(), c.to_str().unwrap()],
            );
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let conn = Connection::open(&a)?;
            conn.execute("ATTACH ?1 AS b", [b.to_str().unwrap()])?;
            conn.execute("ATTACH ?1 AS c", [c.to_str().unwrap()])?;
            let r = format!(
                "{},{},{},{},{},{}",
                int(&conn, "SELECT count(*) FROM main.t WHERE v='a_ok'")?,
                int(&conn, "SELECT count(*) FROM b.t WHERE v='b_ok'")?,
                int(&conn, "SELECT count(*) FROM c.t WHERE v='c_ok'")?,
                text(&conn, "PRAGMA main.integrity_check")?,
                text(&conn, "PRAGMA b.integrity_check")?,
                text(&conn, "PRAGMA c.integrity_check")?,
            );
            drop(conn);
            format!(
                "r={r} j={}/{}/{}",
                exists_any(&beside(&a, "-journal")),
                exists_any(&beside(&b, "-journal")),
                exists_any(&beside(&c, "-journal"))
            )
        }

        "fld_attach_ro_on_crashed_pair" => {
            let a = dir.join("a.db");
            let b = dir.join("b.db");
            fill_table(&a, "a_ok", 250)?;
            fill_table(&b, "b_ok", 250)?;
            let mut ch = spawn_role(&self_bin, "attach-spill-wait", &[a.to_str().unwrap(), b.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let ro_a = open_ro(&a)?;
            let ra = say(int(&ro_a, "SELECT count(*) FROM t"));
            drop(ro_a);
            let ro_b = open_ro(&b)?;
            let rb = say(int(&ro_b, "SELECT count(*) FROM t"));
            drop(ro_b);
            let rw_a = Connection::open(&a)?;
            let rw_b = Connection::open(&b)?;
            format!(
                "ra={ra} rb={rb} a={} b={}",
                int(&rw_a, "SELECT count(*) FROM t WHERE v='a_ok'")?,
                int(&rw_b, "SELECT count(*) FROM t WHERE v='b_ok'")?
            )
        }

        "fld_attach_same_db_twice_no_deadlock" => {
            let a = dir.join("a.db");
            let b = dir.join("b.db");
            fill_table(&a, "a0", 10)?;
            fill_table(&b, "b0", 10)?;
            let c = Connection::open(&a)?;
            c.execute("ATTACH ?1 AS b", [b.to_str().unwrap()])?;
            c.execute_batch("INSERT INTO b.t VALUES (99, 'b1', zeroblob(10)); DETACH b;")?;
            let cb = Connection::open(&b)?;
            let cnt = int(&cb, "SELECT count(*) FROM t")?;
            drop((cb, c));
            format!("cnt={cnt} jb={}", exists_any(&beside(&b, "-journal")))
        }

        "fld_attach_different_journal_modes" => {
            let a = dir.join("a.db");
            let b = dir.join("b.db");
            fill_table(&a, "a_ok", 200)?;
            fill_table(&b, "b_ok", 200)?;
            {
                let cb = Connection::open(&b)?;
                cb.pragma_update(None, "journal_mode", "PERSIST")?;
            }
            let mut ch = spawn_role(&self_bin, "attach-spill-wait", &[a.to_str().unwrap(), b.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let ca = Connection::open(&a)?;
            let cb = Connection::open(&b)?;
            let r = format!(
                "a={} b={} chka={} chkb={}",
                int(&ca, "SELECT count(*) FROM t WHERE v='a_ok'")?,
                int(&cb, "SELECT count(*) FROM t WHERE v='b_ok'")?,
                integrity(&ca),
                integrity(&cb)
            );
            drop((ca, cb));
            r
        }

        // ---- Journal mode & VACUUM transitions ----
        "fld_mode_delete_wal_delete" => {
            fill_table(&db, "init", 100)?;
            let c = Connection::open(&db)?;
            c.pragma_update(None, "journal_mode", "WAL")?;
            c.execute_batch("INSERT INTO t VALUES (500, 'w', zeroblob(50)); PRAGMA wal_checkpoint(TRUNCATE);")?;
            c.pragma_update(None, "journal_mode", "DELETE")?;
            c.execute_batch("BEGIN; INSERT INTO t VALUES (501, 'rb', zeroblob(50)); ROLLBACK; VACUUM;")?;
            drop(c);
            let c2 = Connection::open(&db)?;
            let r = format!("cnt={} chk={}", int(&c2, "SELECT count(*) FROM t")?, integrity(&c2));
            drop(c2);
            format!(
                "{r} j={} w={} s={}",
                exists_any(&beside(&db, "-journal")),
                exists_any(&beside(&db, "-wal")),
                exists_any(&beside(&db, "-shm"))
            )
        }

        "fld_mode_delete_memory_delete" => {
            fill_table(&db, "init", 50)?;
            let c = Connection::open(&db)?;
            c.pragma_update(None, "journal_mode", "MEMORY")?;
            c.execute_batch("INSERT INTO t VALUES (500, 'm', zeroblob(50)); BEGIN; INSERT INTO t VALUES (501, 'rb', zeroblob(50)); ROLLBACK;")?;
            c.pragma_update(None, "journal_mode", "DELETE")?;
            c.execute("INSERT INTO t VALUES (502, 'd', zeroblob(50))", [])?;
            drop(c);
            let c2 = Connection::open(&db)?;
            format!("cnt={} chk={}", int(&c2, "SELECT count(*) FROM t")?, integrity(&c2))
        }

        "fld_mode_delete_off_delete" => {
            fill_table(&db, "init", 50)?;
            let c = Connection::open(&db)?;
            c.pragma_update(None, "journal_mode", "OFF")?;
            c.execute("INSERT INTO t VALUES (500, 'o', zeroblob(50))", [])?;
            c.pragma_update(None, "journal_mode", "DELETE")?;
            c.execute("INSERT INTO t VALUES (501, 'd', zeroblob(50))", [])?;
            drop(c);
            let c2 = Connection::open(&db)?;
            format!("cnt={} chk={}", int(&c2, "SELECT count(*) FROM t")?, integrity(&c2))
        }

        "fld_mode_truncate_to_delete" | "fld_mode_persist_to_delete" => {
            let mode = if case.contains("truncate") { "TRUNCATE" } else { "PERSIST" };
            fill_table(&db, "init", 50)?;
            let c = Connection::open(&db)?;
            c.pragma_update(None, "journal_mode", mode)?;
            c.execute_batch("INSERT INTO t VALUES (500, 'm', zeroblob(50)); BEGIN; INSERT INTO t VALUES (501, 'rb', zeroblob(50)); ROLLBACK;")?;
            c.pragma_update(None, "journal_mode", "DELETE")?;
            c.execute("INSERT INTO t VALUES (502, 'd', zeroblob(50))", [])?;
            drop(c);
            let c2 = Connection::open(&db)?;
            let r = format!("cnt={} chk={}", int(&c2, "SELECT count(*) FROM t")?, integrity(&c2));
            drop(c2);
            format!("{r} j={}", exists_any(&beside(&db, "-journal")))
        }

        "fld_mode_persist_sigkill_idle_and_spilled" | "fld_mode_truncate_sigkill_idle_and_spilled" => {
            let mode = if case.contains("truncate") { "TRUNCATE" } else { "PERSIST" };
            // Part 1: idle SIGKILL after committed tx
            fill_table(&db, "ok", 50)?;
            let mut ch1 = spawn_role(&self_bin, "mode-commit-wait", &[db.to_str().unwrap(), mode]);
            wait_ready(&mut ch1);
            kill_and_wait(ch1);
            let c1 = Connection::open(&db)?;
            c1.execute("INSERT INTO t VALUES (999, 'after1', zeroblob(10))", [])?;
            let cnt1 = int(&c1, "SELECT count(*) FROM t")?;
            drop(c1);
            // Part 2: spilled SIGKILL in same mode
            let db2 = dir.join("app2.db");
            fill_table(&db2, "ok", 300)?;
            {
                let c = Connection::open(&db2)?;
                c.pragma_update(None, "journal_mode", mode)?;
            }
            let mut ch2 = spawn_role(&self_bin, "spill-wait", &[db2.to_str().unwrap()]);
            wait_ready(&mut ch2);
            kill_and_wait(ch2);
            let c2 = Connection::open(&db2)?;
            let good2 = int(&c2, "SELECT count(*) FROM t WHERE v='ok'")?;
            let bad2 = int(&c2, "SELECT count(*) FROM t WHERE v='never'")?;
            let chk2 = integrity(&c2);
            format!("cnt1={cnt1} good2={good2} bad2={bad2} chk2={chk2}")
        }

        "fld_vacuum_all_modes_and_vacuum_into" => {
            let mut res = Vec::new();
            for mode in ["DELETE", "TRUNCATE", "PERSIST", "WAL"] {
                let p = dir.join(format!("{mode}.db"));
                let copy = dir.join(format!("{mode}-copy.db"));
                fill_table(&p, "init", 120)?;
                let c = Connection::open(&p)?;
                c.pragma_update(None, "journal_mode", mode)?;
                c.execute_batch("DELETE FROM t WHERE id > 40; VACUUM;")?;
                c.execute("VACUUM INTO ?1", [copy.to_str().unwrap()])?;
                drop(c);
                let s = shell(&copy, "SELECT count(*) FROM t; PRAGMA integrity_check;");
                res.push(format!("{mode}:{s}"));
            }
            res.join(" ")
        }

        "fld_vacuum_spilled_sigkill_after" => {
            fill_table(&db, "init", 300)?;
            {
                let c = Connection::open(&db)?;
                c.execute_batch("DELETE FROM t WHERE id > 250; VACUUM;")?;
            }
            let mut ch = spawn_role(&self_bin, "spill-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = Connection::open(&db)?;
            format!(
                "ok={} never={} chk={}",
                int(&c, "SELECT count(*) FROM t WHERE v='init'")?,
                int(&c, "SELECT count(*) FROM t WHERE v='never'")?,
                integrity(&c)
            )
        }

        // ---- 0.2.23..0.2.26 backward-compatibility promise ----
        "fld_old_0223_hot_journal_rw" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&self_bin, "spill-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            make_0223_hot_state(&db);
            let c = Connection::open(&db)?;
            let good = int(&c, "SELECT count(*) FROM t WHERE v='committed'")?;
            let bad = int(&c, "SELECT count(*) FROM t WHERE v='never'")?;
            let chk = integrity(&c);
            c.execute("INSERT INTO t VALUES (999, 'after', zeroblob(10))", [])?;
            drop(c);
            format!(
                "good={good} bad={bad} chk={chk} j={} ox={}",
                exists_any(&beside(&db, "-journal")),
                exists_any(&beside(&db, "-journal-ox"))
            )
        }

        "fld_old_0223_hot_journal_ro_then_rw" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&self_bin, "spill-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            make_0223_hot_state(&db);
            let before = fs::read(&db).unwrap();
            let ro = open_ro(&db)?;
            let r_ro = say(int(&ro, "SELECT count(*) FROM t"));
            drop(ro);
            let same = before == fs::read(&db).unwrap();
            let rw = Connection::open(&db)?;
            let good = int(&rw, "SELECT count(*) FROM t WHERE v='committed'")?;
            let chk = integrity(&rw);
            drop(rw);
            format!(
                "ro={r_ro} same={same} good={good} chk={chk} j={} ox={}",
                exists_any(&beside(&db, "-journal")),
                exists_any(&beside(&db, "-journal-ox"))
            )
        }

        "fld_old_0223_empty_link_rw" => {
            fill_table(&db, "committed", 20)?;
            let st = spawn_role(&self_bin, "open-read-exit", &[db.to_str().unwrap()])
                .wait()
                .unwrap();
            assert!(st.success());
            make_0223_empty_state(&db);
            let c = Connection::open(&db)?;
            let n = int(&c, "SELECT count(*) FROM t")?;
            c.execute("INSERT INTO t VALUES (999, 'after', zeroblob(10))", [])?;
            let n2 = int(&c, "SELECT count(*) FROM t")?;
            drop(c);
            format!("n={n} n2={n2} j={}", exists_any(&beside(&db, "-journal")))
        }

        "fld_old_0223_empty_link_ro_then_rw" => {
            fill_table(&db, "committed", 20)?;
            let st = spawn_role(&self_bin, "open-read-exit", &[db.to_str().unwrap()])
                .wait()
                .unwrap();
            assert!(st.success());
            make_0223_empty_state(&db);
            let ro = open_ro(&db)?;
            let n1 = int(&ro, "SELECT count(*) FROM t")?;
            drop(ro);
            let rw = Connection::open(&db)?;
            rw.execute("INSERT INTO t VALUES (999, 'after', zeroblob(10))", [])?;
            let n2 = int(&rw, "SELECT count(*) FROM t")?;
            drop(rw);
            format!("n1={n1} n2={n2} j={}", exists_any(&beside(&db, "-journal")))
        }

        "fld_old_0223_cold_journal_rw" => {
            fill_table(&db, "committed", 50)?;
            let st = spawn_role(&self_bin, "open-read-exit", &[db.to_str().unwrap()])
                .wait()
                .unwrap();
            assert!(st.success());
            make_0223_empty_state(&db);
            if exists_any(&beside(&db, "-journal")) {
                fs::write(beside(&db, "-journal-ox"), vec![0u8; 512]).unwrap();
            } else {
                fs::write(beside(&db, "-journal"), vec![0u8; 512]).unwrap();
            }
            let c = Connection::open(&db)?;
            let n = int(&c, "SELECT count(*) FROM t")?;
            c.execute("INSERT INTO t VALUES (999, 'after', zeroblob(10))", [])?;
            drop(c);
            let c2 = Connection::open(&db)?;
            let chk = integrity(&c2);
            drop(c2);
            format!(
                "n={n} chk={chk} j={} ox={}",
                exists_any(&beside(&db, "-journal")),
                exists_any(&beside(&db, "-journal-ox"))
            )
        }

        "fld_old_0223_moved_with_db_rw" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&self_bin, "spill-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            make_0223_hot_state(&db);
            let moved = dir.join("moved.db");
            fs::rename(&db, &moved).unwrap();
            fs::rename(beside(&db, "-journal"), beside(&moved, "-journal")).unwrap();
            if exists_any(&beside(&db, "-journal-ox")) {
                fs::rename(beside(&db, "-journal-ox"), beside(&moved, "-journal-ox")).unwrap();
            }
            let c = Connection::open(&moved)?;
            let good = int(&c, "SELECT count(*) FROM t WHERE v='committed'")?;
            let bad = int(&c, "SELECT count(*) FROM t WHERE v='never'")?;
            let chk = integrity(&c);
            drop(c);
            format!("good={good} bad={bad} chk={chk} j={}", exists_any(&beside(&moved, "-journal")))
        }

        // ---- Documented 3-line shell recovery snippet in docs/ox-rusqlite.md ----
        "fld_doc_snippet_spilled_sigkill" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&self_bin, "spill-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            run_3line_doc_snippet(dir, "app.db");
            let s = shell(&db, "SELECT count(*) FROM t WHERE v='committed'; SELECT count(*) FROM t WHERE v='never'; PRAGMA integrity_check; INSERT INTO t VALUES (999, 'after', zeroblob(10));");
            format!("s={s} j={}", exists_any(&beside(&db, "-journal")))
        }

        "fld_doc_snippet_exit_without_close" => {
            fill_table(&db, "committed", 20)?;
            let st = spawn_role(&self_bin, "open-read-exit", &[db.to_str().unwrap()])
                .wait()
                .unwrap();
            assert!(st.success());
            run_3line_doc_snippet(dir, "app.db");
            let s = shell(&db, "SELECT count(*) FROM t; INSERT INTO t VALUES (999, 'after', zeroblob(10)); PRAGMA integrity_check;");
            format!("s={s} j={}", exists_any(&beside(&db, "-journal")))
        }

        "fld_doc_snippet_linked_jrn_exit" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&orig_bin, "spill-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let st = spawn_role(&self_bin, "open-read-exit", &[db.to_str().unwrap()])
                .wait()
                .unwrap();
            assert!(st.success());
            run_3line_doc_snippet(dir, "app.db");
            let s = shell(&db, "SELECT count(*) FROM t WHERE v='committed'; INSERT INTO t VALUES (999, 'after', zeroblob(10)); PRAGMA integrity_check;");
            let leftover = fs::read_dir(dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().contains("jrn"))
                .count();
            format!("s={s} j={} leftover={leftover}", exists_any(&beside(&db, "-journal")))
        }

        "fld_doc_snippet_persist_spilled_sigkill" => {
            fill_table(&db, "committed", 300)?;
            {
                let c = Connection::open(&db)?;
                c.pragma_update(None, "journal_mode", "PERSIST")?;
            }
            let mut ch = spawn_role(&self_bin, "spill-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            run_3line_doc_snippet(dir, "app.db");
            let s = shell(&db, "SELECT count(*) FROM t WHERE v='committed'; SELECT count(*) FROM t WHERE v='never'; PRAGMA integrity_check;");
            format!("s={s} j={}", exists_any(&beside(&db, "-journal")))
        }

        // ---- Filename lengths, umask, symlinks, hardlinks, mtime_nsec=0, vfs=unix, rechecks ----
        "fld_long_names_230_to_248" => {
            let mut parts = Vec::new();
            for len in [230usize, 240, 244, 245, 246, 247, 248] {
                let p = dir.join("x".repeat(len));
                let r = Connection::open(&p).and_then(|c| {
                    c.execute_batch(
                        "CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);
                         BEGIN;
                         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<=120)
                         INSERT INTO t SELECT i, zeroblob(900) FROM n;
                         COMMIT;
                         BEGIN; INSERT INTO t VALUES (999, zeroblob(100)); ROLLBACK;",
                    )?;
                    int(&c, "SELECT count(*) FROM t")
                });
                parts.push(format!("{len}:{}", say(r)));
            }
            parts.join(" ")
        }

        "fld_long_name_247_hot_journal_recovery" => {
            let p = dir.join("z".repeat(247));
            fill_table(&p, "committed", 300)?;
            let mut ch = spawn_role(&orig_bin, "spill-wait", &[p.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = Connection::open(&p)?;
            let good = int(&c, "SELECT count(*) FROM t WHERE v='committed'")?;
            let bad = int(&c, "SELECT count(*) FROM t WHERE v='never'")?;
            let chk = integrity(&c);
            c.execute("INSERT INTO t VALUES (999, 'ok', zeroblob(10))", [])?;
            drop(c);
            format!("good={good} bad={bad} chk={chk}")
        }

        "fld_umask_077_crash_and_reopen" => {
            let st = Command::new("sh")
                .arg("-c")
                .arg("umask 077 && exec \"$1\" child create-fill \"$2\"")
                .arg("_")
                .arg(&self_bin)
                .arg(&db)
                .status()
                .unwrap();
            assert!(st.success());
            let mut ch = Command::new("sh")
                .arg("-c")
                .arg("umask 077 && exec \"$1\" child spill-wait \"$2\"")
                .arg("_")
                .arg(&self_bin)
                .arg(&db)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = Connection::open(&db)?;
            let good = int(&c, "SELECT count(*) FROM t WHERE v='init'")?;
            let bad = int(&c, "SELECT count(*) FROM t WHERE v='never'")?;
            let chk = integrity(&c);
            c.execute("INSERT INTO t VALUES (999, 'ok', zeroblob(10))", [])?;
            drop(c);
            format!("good={good} bad={bad} chk={chk}")
        }

        "fld_symlink_db_across_dirs_crash" => {
            let d1 = dir.join("d1");
            let d2 = dir.join("d2");
            fs::create_dir_all(&d1).unwrap();
            fs::create_dir_all(&d2).unwrap();
            let real = d1.join("real.db");
            let link = d2.join("link.db");
            fill_table(&real, "committed", 300)?;
            unix_fs::symlink("../d1/real.db", &link).unwrap();
            let mut ch = spawn_role(&self_bin, "spill-wait", &[link.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = Connection::open(&real)?;
            let good = int(&c, "SELECT count(*) FROM t WHERE v='committed'")?;
            let bad = int(&c, "SELECT count(*) FROM t WHERE v='never'")?;
            let chk = integrity(&c);
            drop(c);
            format!("good={good} bad={bad} chk={chk} j={}", exists_any(&beside(&real, "-journal")))
        }

        "fld_hardlink_db_sequential_delete_mode" => {
            fill_table(&db, "init", 10)?;
            let hard = dir.join("hard.db");
            fs::hard_link(&db, &hard).unwrap();
            {
                let c = Connection::open(&db)?;
                c.execute("INSERT INTO t VALUES (100, 'a', zeroblob(10))", [])?;
            }
            let c2 = Connection::open(&hard)?;
            c2.execute("INSERT INTO t VALUES (101, 'b', zeroblob(10))", [])?;
            let cnt = int(&c2, "SELECT count(*) FROM t")?;
            drop(c2);
            format!("cnt={cnt}")
        }

        "fld_mtime_zero_nsec_recent_hot_journal" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&orig_bin, "spill-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
            let st = Command::new("touch")
                .args(["-d", &format!("@{secs}"), db.to_str().unwrap()])
                .status()
                .unwrap();
            assert!(st.success());
            let c = Connection::open(&db)?;
            let r = say(int(&c, "SELECT count(*) FROM t WHERE v='committed'"));
            format!("r={r}")
        }

        "fld_vfs_unix_turns_with_orig_shell" => {
            fill_table(&db, "init", 10)?;
            let c = open_unix(&db)?;
            let n1 = int(&c, "SELECT count(*) FROM t")?;
            c.execute("INSERT INTO t VALUES (100, 'ox1', zeroblob(10))", [])?;
            let s = shell(&db, "INSERT INTO t VALUES (101, 'sh', zeroblob(10)); SELECT count(*) FROM t;");
            let n2 = int(&c, "SELECT count(*) FROM t")?;
            drop(c);
            format!("n1={n1} s={s} n2={n2}")
        }

        "fld_ro_connection_sees_orig_writes" => {
            fill_table(&db, "init", 10)?;
            let ro = open_ro(&db)?;
            let n1 = int(&ro, "SELECT count(*) FROM t")?;
            let s = shell(&db, "INSERT INTO t VALUES (101, 'sh', zeroblob(10)); SELECT count(*) FROM t;");
            let n2 = int(&ro, "SELECT count(*) FROM t")?;
            drop(ro);
            format!("n1={n1} s={s} n2={n2}")
        }

        // ---- 0.2.27 regression re-checks of 0.2.23 closed locking bugs ----
        "fld_recheck_backup_restored_after_kill" => {
            fill_table(&db, "monday", 300)?;
            fs::copy(&db, dir.join("backup.db")).unwrap();
            fill_table(&db, "sunday", 300)?;
            let mut ch = spawn_role(&self_bin, "spill-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            for end in ["", "-journal", "-wal", "-shm"] {
                let p = beside(&db, end);
                let _ = fs::remove_file(&p).or_else(|_| fs::remove_dir_all(&p));
            }
            fs::copy(dir.join("backup.db"), &db).unwrap();
            let c = Connection::open(&db)?;
            let m = int(&c, "SELECT count(*) FROM t WHERE v='monday'")?;
            let s = int(&c, "SELECT count(*) FROM t WHERE v='sunday'")?;
            let chk = integrity(&c);
            drop(c);
            format!("m={m} s={s} chk={chk} same={}", fs::read(&db).unwrap() == fs::read(dir.join("backup.db")).unwrap())
        }

        "fld_recheck_moved_with_journal_after_kill" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&self_bin, "spill-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let moved = dir.join("moved.db");
            fs::rename(&db, &moved).unwrap();
            fs::rename(beside(&db, "-journal"), beside(&moved, "-journal")).unwrap();
            let c = Connection::open(&moved)?;
            format!(
                "ok={} never={} chk={}",
                int(&c, "SELECT count(*) FROM t WHERE v='committed'")?,
                int(&c, "SELECT count(*) FROM t WHERE v='never'")?,
                integrity(&c)
            )
        }

        "fld_recheck_folder_and_file_rotated" => {
            let sub = dir.join("new");
            fs::create_dir(&sub).unwrap();
            let p = sub.join("app.db");
            let c = Connection::open(&p)?;
            c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);")?;
            let data = dir.join("data");
            fs::rename(&sub, &data).unwrap();
            drop(c);
            let s1 = shell(&data.join("app.db"), "SELECT count(*) FROM t");
            // rotate
            let rdb = dir.join("rot.db");
            let old = Connection::open(&rdb)?;
            old.execute_batch("CREATE TABLE t(x)")?;
            fs::rename(&rdb, dir.join("rot.1.db")).unwrap();
            let new = Connection::open(&rdb)?;
            new.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1); BEGIN; INSERT INTO t VALUES (2);")?;
            drop(old);
            new.execute_batch("COMMIT;")?;
            drop(new);
            let cnt = int(&Connection::open(&rdb)?, "SELECT count(*) FROM t")?;
            format!("s1={s1} rot_cnt={cnt} rot_j={}", exists_any(&beside(&rdb, "-journal")))
        }

        "fld_recheck_killed_then_readers" => {
            let mut lost = 0;
            for _ in 0..10 {
                for end in ["", "-journal", "-journal-ox"] {
                    let p = beside(&db, end);
                    let _ = fs::remove_file(&p).or_else(|_| fs::remove_dir_all(&p));
                }
                fill_table(&db, "committed", 250)?;
                let mut ch = spawn_role(&self_bin, "spill-wait", &[db.to_str().unwrap()]);
                wait_ready(&mut ch);
                kill_and_wait(ch);
                let mut r1 = spawn_role(&self_bin, "ro-poll-short", &[db.to_str().unwrap()]);
                let mut r2 = spawn_role(&self_bin, "ro-poll-short", &[db.to_str().unwrap()]);
                let _ = r1.wait();
                let _ = r2.wait();
                let c = Connection::open(&db)?;
                if int(&c, "SELECT count(*) FROM t WHERE v='committed'")? != 251 {
                    lost += 1;
                }
            }
            format!("lost={lost}")
        }

        "fld_recheck_ro_after_rw_close" => {
            fill_table(&db, "a", 10)?;
            let w = Connection::open(&db)?;
            w.execute("UPDATE t SET v='b'", [])?;
            let ro = open_ro(&db)?;
            drop(w);
            let n1 = int(&ro, "SELECT count(*) FROM t WHERE v='b'")?;
            let out = Command::new(&self_bin)
                .args(["child", "ro-read-once", db.to_str().unwrap()])
                .output()
                .unwrap();
            let n2 = String::from_utf8_lossy(&out.stdout).trim().to_string();
            format!("n1={n1} n2={n2}")
        }

        "fld_two_ox_procs_vfs_unix_concurrent_writers" => {
            let c = Connection::open(&db)?;
            c.execute_batch("CREATE TABLE t(who TEXT, seq INTEGER, b BLOB);")?;
            drop(c);
            let mut ch1 = spawn_role(&self_bin, "unix-batch-writer", &[db.to_str().unwrap(), "p1", "1"]);
            let mut ch2 = spawn_role(&self_bin, "unix-batch-writer", &[db.to_str().unwrap(), "p2", "31"]);
            let s1 = ch1.wait().unwrap();
            let s2 = ch2.wait().unwrap();
            let c = Connection::open(&db)?;
            format!(
                "s1={} s2={} cnt={} sum={} chk={}",
                s1.success(),
                s2.success(),
                int(&c, "SELECT count(*) FROM t")?,
                int(&c, "SELECT sum(seq) FROM t")?,
                integrity(&c)
            )
        }

        "fld_copy_r_after_sigkill_same_and_other_dir" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&self_bin, "spill-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let copy1 = dir.join("copy1.db");
            let sub = dir.join("sub");
            fs::create_dir_all(&sub).unwrap();
            let copy2 = sub.join("copy2.db");
            let st1 = Command::new("cp")
                .args(["-r", db.to_str().unwrap(), copy1.to_str().unwrap()])
                .status()
                .unwrap();
            let st2 = Command::new("cp")
                .args(["-r", beside(&db, "-journal").to_str().unwrap(), beside(&copy1, "-journal").to_str().unwrap()])
                .status()
                .unwrap();
            let st3 = Command::new("cp")
                .args(["-r", db.to_str().unwrap(), copy2.to_str().unwrap()])
                .status()
                .unwrap();
            let st4 = Command::new("cp")
                .args(["-r", beside(&db, "-journal").to_str().unwrap(), beside(&copy2, "-journal").to_str().unwrap()])
                .status()
                .unwrap();
            assert!(st1.success() && st2.success() && st3.success() && st4.success());
            let c1 = Connection::open(&copy1)?;
            let r1 = format!("{}/{}/{}", int(&c1, "SELECT count(*) FROM t WHERE v='committed'")?, int(&c1, "SELECT count(*) FROM t WHERE v='never'")?, integrity(&c1));
            drop(c1);
            let c2 = Connection::open(&copy2)?;
            let r2 = format!("{}/{}/{}", int(&c2, "SELECT count(*) FROM t WHERE v='committed'")?, int(&c2, "SELECT count(*) FROM t WHERE v='never'")?, integrity(&c2));
            drop(c2);
            format!(
                "r1={r1} r2={r2} j1={} j2={}",
                exists_any(&beside(&copy1, "-journal")),
                exists_any(&beside(&copy2, "-journal"))
            )
        }

        "fld_ro_dir_read_and_memory_write" => {
            use std::os::unix::fs::PermissionsExt;
            let ro_dir = dir.join("ro_dir");
            fs::create_dir_all(&ro_dir).unwrap();
            let rdb = ro_dir.join("app.db");
            fill_table(&rdb, "init", 20)?;
            fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o555)).unwrap();
            let r_rw = Connection::open(&rdb).and_then(|c| int(&c, "SELECT count(*) FROM t"));
            let r_ro = open_ro(&rdb).and_then(|c| int(&c, "SELECT count(*) FROM t"));
            let r_mem = Connection::open(&rdb).and_then(|c| {
                c.pragma_update(None, "journal_mode", "MEMORY")?;
                c.execute("INSERT INTO t VALUES (100, 'm', zeroblob(10))", [])?;
                int(&c, "SELECT count(*) FROM t")
            });
            let r_off = Connection::open(&rdb).and_then(|c| {
                c.pragma_update(None, "journal_mode", "OFF")?;
                c.execute("INSERT INTO t VALUES (101, 'o', zeroblob(10))", [])?;
                int(&c, "SELECT count(*) FROM t")
            });
            fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o755)).unwrap();
            format!("rw={} ro={} mem={} off={}", say(r_rw), say(r_ro), say(r_mem), say(r_off))
        }

        "fld_attach_inproc_conflict_and_rollback" => {
            let a = dir.join("a.db");
            let b = dir.join("b.db");
            fill_table(&a, "a0", 50)?;
            fill_table(&b, "b0", 50)?;
            let c1 = Connection::open(&a)?;
            c1.execute("ATTACH ?1 AS b", [b.to_str().unwrap()])?;
            let c2 = Connection::open(&b)?;
            zero_busy(&c2);
            c1.execute_batch("BEGIN IMMEDIATE; UPDATE main.t SET v='a1'; UPDATE b.t SET v='b1';")?;
            let during = say(c2.execute("INSERT INTO t VALUES (999, 'c2', zeroblob(10))", []));
            c1.execute_batch("ROLLBACK;")?;
            let after = say_ok(c2.execute("INSERT INTO t VALUES (999, 'c2', zeroblob(10))", []).map(|_| ()));
            let seen = int(&c1, "SELECT count(*) FROM b.t WHERE v='c2'")?;
            format!("during={during} after={after} seen={seen}")
        }

        "fld_attach_sigkill_then_one_restored_from_backup" => {
            let a = dir.join("a.db");
            let b = dir.join("b.db");
            fill_table(&a, "a_ok", 250)?;
            fill_table(&b, "b_bak", 100)?;
            fs::copy(&b, dir.join("b_bak.db")).unwrap();
            fill_table(&b, "b_ok", 250)?;
            let mut ch = spawn_role(&self_bin, "attach-spill-wait", &[a.to_str().unwrap(), b.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let bj = beside(&b, "-journal");
            let _ = fs::remove_file(&bj).or_else(|_| fs::remove_dir_all(&bj));
            fs::copy(dir.join("b_bak.db"), &b).unwrap();
            let c = Connection::open(&a)?;
            c.execute("ATTACH ?1 AS b", [b.to_str().unwrap()])?;
            let r = format!(
                "a={} b={} chka={} chkb={}",
                int(&c, "SELECT count(*) FROM main.t WHERE v='a_ok'")?,
                int(&c, "SELECT count(*) FROM b.t WHERE v='b_bak'")?,
                text(&c, "PRAGMA main.integrity_check")?,
                text(&c, "PRAGMA b.integrity_check")?,
            );
            drop(c);
            format!("{r} ja={} jb={}", exists_any(&beside(&a, "-journal")), exists_any(&beside(&b, "-journal")))
        }

        "fld_symlink_dir_to_db_crash_reopen_real" => {
            let d1 = dir.join("real_dir");
            fs::create_dir_all(&d1).unwrap();
            let dlink = dir.join("link_dir");
            unix_fs::symlink(&d1, &dlink).unwrap();
            let real = d1.join("app.db");
            let via_link = dlink.join("app.db");
            fill_table(&real, "committed", 300)?;
            let mut ch = spawn_role(&self_bin, "spill-wait", &[via_link.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let c = Connection::open(&real)?;
            let good = int(&c, "SELECT count(*) FROM t WHERE v='committed'")?;
            let bad = int(&c, "SELECT count(*) FROM t WHERE v='never'")?;
            let chk = integrity(&c);
            drop(c);
            format!("good={good} bad={bad} chk={chk} j={}", exists_any(&beside(&real, "-journal")))
        }

        "fld_mtime_zero_nsec_recent_hot_journal_zero_busy" => {
            fill_table(&db, "committed", 300)?;
            let mut ch = spawn_role(&orig_bin, "spill-wait", &[db.to_str().unwrap()]);
            wait_ready(&mut ch);
            kill_and_wait(ch);
            let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
            let st = Command::new("touch")
                .args(["-d", &format!("@{secs}"), db.to_str().unwrap()])
                .status()
                .unwrap();
            assert!(st.success());
            let c = Connection::open(&db)?;
            zero_busy(&c);
            let r = say(int(&c, "SELECT count(*) FROM t WHERE v='committed'"));
            format!("r={r}")
        }

        _ => return Ok(None),
    };
    Ok(Some(out))
}

pub fn run_child(role: &str, args: &[String]) -> Option<()> {
    match role {
        "create-fill" => {
            let db = Path::new(&args[0]);
            fill_table(db, "init", 300).unwrap();
            Some(())
        }
        "spill-wait" => {
            let db = Path::new(&args[0]);
            let c = Connection::open(db).unwrap();
            c.execute_batch("PRAGMA cache_size=5; BEGIN; UPDATE t SET v='never', b=zeroblob(902);").unwrap();
            println!("READY");
            sleep(Duration::from_secs(60));
            Some(())
        }
        "attach-spill-wait" => {
            let a = Path::new(&args[0]);
            let b = Path::new(&args[1]);
            let c = Connection::open(a).unwrap();
            c.execute("ATTACH ?1 AS b", [b.to_str().unwrap()]).unwrap();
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
        "attach3-spill-wait" => {
            let a = Path::new(&args[0]);
            let b = Path::new(&args[1]);
            let cc = Path::new(&args[2]);
            let c = Connection::open(a).unwrap();
            c.execute("ATTACH ?1 AS b", [b.to_str().unwrap()]).unwrap();
            c.execute("ATTACH ?1 AS c", [cc.to_str().unwrap()]).unwrap();
            c.execute_batch(
                "PRAGMA main.cache_size=5; PRAGMA b.cache_size=5; PRAGMA c.cache_size=5;
                 BEGIN;
                 UPDATE main.t SET v='never', b=zeroblob(902);
                 UPDATE b.t SET v='never', b=zeroblob(902);
                 UPDATE c.t SET v='never', b=zeroblob(902);",
            ).unwrap();
            println!("READY");
            sleep(Duration::from_secs(60));
            Some(())
        }
        "mode-commit-wait" => {
            let db = Path::new(&args[0]);
            let mode = &args[1];
            let c = Connection::open(db).unwrap();
            c.pragma_update(None, "journal_mode", mode).unwrap();
            c.execute("INSERT INTO t VALUES (500, 'm', zeroblob(10))", []).unwrap();
            println!("READY");
            sleep(Duration::from_secs(60));
            Some(())
        }
        "open-read-exit" => {
            let db = Path::new(&args[0]);
            let c = Connection::open(db).unwrap();
            let _ = int(&c, "SELECT count(*) FROM t").unwrap();
            std::mem::forget(c);
            std::process::exit(0);
        }
        "ro-poll-short" => {
            let db = Path::new(&args[0]);
            let c = open_ro(db).unwrap();
            for _ in 0..10 {
                let _ = int(&c, "SELECT count(*) FROM t");
                sleep(Duration::from_millis(5));
            }
            Some(())
        }
        "ro-read-once" => {
            let db = Path::new(&args[0]);
            let c = open_ro(db).unwrap();
            println!("{}", say(int(&c, "SELECT count(*) FROM t")));
            Some(())
        }
        "unix-batch-writer" => {
            let db = Path::new(&args[0]);
            let who = &args[1];
            let start: i64 = args[2].parse().unwrap();
            let c = open_unix(db).unwrap();
            wait_busy(&c, 5000);
            for i in 0..30 {
                c.execute("INSERT INTO t VALUES (?1, ?2, zeroblob(100))", (who, start + i)).unwrap();
                if i == 10 {
                    c.execute_batch("BEGIN; INSERT INTO t VALUES ('rb', -1, zeroblob(50)); ROLLBACK;").unwrap();
                }
                if i == 20 {
                    c.execute_batch("SAVEPOINT s1; INSERT INTO t VALUES ('sp', -2, zeroblob(50)); ROLLBACK TO s1; RELEASE s1;").unwrap();
                }
            }
            Some(())
        }
        _ => None,
    }
}
