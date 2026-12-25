use crate::util::*;
use rusqlite::backup::{Backup, Progress, StepResult};
use rusqlite::{Connection, OpenFlags, Result};
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

pub const CASES: &[&str] = &[
    "backup_step_zero_before_and_during",
    "backup_step_negative_values",
    "backup_step_after_done_and_progress",
    "backup_drop_midway_rollback_and_reuse",
    "backup_attached_source_and_dest",
    "backup_attached_quoted_name_and_temp",
    "backup_page_size_512_to_65536_multipiece",
    "backup_page_size_65536_to_512_multipiece",
    "backup_page_size_mismatch_empty_to_nonempty",
    "backup_page_size_mismatch_nonempty_mem_to_mem",
    "backup_page_size_mismatch_file_nonempty_wal_and_del",
    "backup_empty_0_page_to_wal_same_and_diff_page_size",
    "backup_wal_to_delete_and_delete_to_wal",
    "backup_wal_to_memory_and_memory_to_wal",
    "backup_same_conn_source_write_mid_backup_file",
    "backup_same_conn_source_write_mid_backup_mem",
    "backup_other_conn_shrinks_source_vacuum",
    "backup_other_conn_grows_source_multipiece",
    "backup_kept_false_source_in_begin_other_writes",
    "backup_destination_busy_then_retry_multipiece",
    "backup_destination_busy_then_source_changes",
    "backup_destination_busy_timeout_waits_for_release",
    "backup_destination_readonly_open",
    "backup_destination_in_active_transaction",
    "backup_from_writable_schema_damaged_sql",
    "backup_large_schema_spanning_multiple_pages",
    "backup_metadata_user_version_app_id_autovacuum_freelist",
    "backup_run_to_completion_and_conn_backup",
    "backup_non_existent_db_name",
    "backup_two_backups_concurrent_same_source",
    "backup_from_1_page_and_2_page_dbs",
    "backup_over_1gib_lock_byte_page_mismatched",
    "backup_from_with_busy_handler_refused",
    "backup_to_with_busy_handler_refused",
    "backup_bidirectional_two_connections",
    "backup_source_with_encoding_utf16",
];

fn sr_str(r: &Result<StepResult>) -> String {
    match r {
        Ok(StepResult::Done) => "Done".into(),
        Ok(StepResult::More) => "More".into(),
        Ok(StepResult::Busy) => "Busy".into(),
        Ok(StepResult::Locked) => "Locked".into(),
        Ok(other) => format!("{other:?}"),
        Err(e) => full(e),
    }
}

fn prog_str(p: Progress) -> String {
    format!("{}/{}", p.remaining, p.pagecount)
}

fn fill_big(c: &Connection, n: i64, blob_sz: usize) -> Result<()> {
    c.execute_batch(&format!(
        "CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);
         BEGIN;
         WITH RECURSIVE r(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM r WHERE i<={n})
         INSERT INTO t SELECT i, zeroblob({blob_sz}) FROM r;
         COMMIT;"
    ))
}

fn digest(c: &Connection) -> Result<String> {
    c.query_row(
        "SELECT count(*)||':'||coalesce(sum(id),0)||':'||coalesce(sum(length(b)),0)||':'||coalesce(max(hex(substr(b,1,4))),'') FROM t",
        [],
        |r| r.get(0),
    )
}

pub fn run(case: &str, dir: &Path) -> Result<Option<String>> {
    let out = match case {
        "backup_step_zero_before_and_during" => {
            let from = Connection::open(dir.join("from.db"))?;
            fill_big(&from, 40, 1000)?;
            let mut to = Connection::open_in_memory()?;
            let b = Backup::new(&from, &mut to)?;
            let p0 = prog_str(b.progress());
            let s0 = sr_str(&b.step(0));
            let p1 = prog_str(b.progress());
            let s1 = sr_str(&b.step(2));
            let p2 = prog_str(b.progress());
            from.execute("INSERT INTO t VALUES(999, zeroblob(1000))", [])?;
            let s2 = sr_str(&b.step(0));
            let p3 = prog_str(b.progress());
            let s3 = sr_str(&b.step(-1));
            let p4 = prog_str(b.progress());
            drop(b);
            let empty = Connection::open_in_memory()?;
            let mut to2 = Connection::open_in_memory()?;
            let b2 = Backup::new(&empty, &mut to2)?;
            let e0 = sr_str(&b2.step(0));
            let ep = prog_str(b2.progress());
            let e1 = sr_str(&b2.step(0));
            format!("p=({p0},{p1},{p2},{p3},{p4}) s=({s0},{s1},{s2},{s3}) empty=({e0},{ep},{e1}) d={}", digest(&to)?)
        }
        "backup_step_negative_values" => {
            let from = Connection::open_in_memory()?;
            fill_big(&from, 60, 1000)?;
            let mut res = Vec::new();
            for n in [-1, -5, i32::MIN] {
                let mut to = Connection::open_in_memory()?;
                let b = Backup::new(&from, &mut to)?;
                let s = sr_str(&b.step(n));
                let p = prog_str(b.progress());
                drop(b);
                res.push(format!("{n}:{s}:{p}:{}", digest(&to)?));
            }
            res.join(" ")
        }
        "backup_step_after_done_and_progress" => {
            let from = Connection::open_in_memory()?;
            fill_big(&from, 30, 1000)?;
            let mut to = Connection::open_in_memory()?;
            let b = Backup::new(&from, &mut to)?;
            let s1 = sr_str(&b.step(-1));
            let p1 = prog_str(b.progress());
            let s2 = sr_str(&b.step(5));
            let p2 = prog_str(b.progress());
            let s3 = sr_str(&b.step(-1));
            let p3 = prog_str(b.progress());
            format!("{s1}({p1}) {s2}({p2}) {s3}({p3})")
        }
        "backup_drop_midway_rollback_and_reuse" => {
            let from = Connection::open(dir.join("from.db"))?;
            fill_big(&from, 2500, 1100)?;
            let mut results = Vec::new();
            for (tag, mode) in [("mem", ""), ("del", "DELETE"), ("wal", "WAL")] {
                let mut to = if tag == "mem" {
                    Connection::open_in_memory()?
                } else {
                    let c = Connection::open(dir.join(format!("to-{tag}.db")))?;
                    c.query_row(&format!("PRAGMA journal_mode={mode}"), [], |_| Ok(()))?;
                    c
                };
                to.execute_batch("CREATE TABLE keep(v); INSERT INTO keep VALUES(42);")?;
                {
                    let b = Backup::new(&from, &mut to)?;
                    let s = sr_str(&b.step(5));
                    assert_eq!(s, "More");
                    drop(b);
                }
                let k = int(&to, "SELECT v FROM keep")?;
                to.execute("INSERT INTO keep VALUES(43)", [])?;
                let cnt = int(&to, "SELECT count(*) FROM keep")?;
                let b2 = Backup::new(&from, &mut to)?;
                let s2 = sr_str(&b2.step(-1));
                drop(b2);
                results.push(format!("{tag}:k={k},cnt={cnt},s2={s2},d={}", digest(&to)?));
            }
            results.join(" ")
        }
        "backup_attached_source_and_dest" => {
            let src_main = Connection::open(dir.join("src_main.db"))?;
            let src_aux_p = dir.join("src_aux.db");
            {
                let c = Connection::open(&src_aux_p)?;
                fill_big(&c, 2200, 1100)?;
            }
            src_main.execute(&format!("ATTACH '{}' AS aux", src_aux_p.display()), [])?;
            let mut dst_main = Connection::open(dir.join("dst_main.db"))?;
            let dst_aux_p = dir.join("dst_aux.db");
            dst_main.execute(&format!("ATTACH '{}' AS dst_aux", dst_aux_p.display()), [])?;
            {
                let b = Backup::new_with_names(&src_main, "aux", &mut dst_main, "dst_aux")?;
                let mut steps = 0;
                while matches!(b.step(300)?, StepResult::More) {
                    steps += 1;
                }
                assert!(steps >= 2);
            }
            let d = dst_main.query_row(
                "SELECT count(*)||':'||sum(id)||':'||sum(length(b)) FROM dst_aux.t",
                [],
                |r| r.get::<_, String>(0),
            )?;
            let ic = text(&dst_main, "PRAGMA dst_aux.integrity_check")?;
            format!("d={d} ic={ic}")
        }
        "backup_attached_quoted_name_and_temp" => {
            let src = Connection::open(dir.join("src.db"))?;
            let aux_p = dir.join("aux_q.db");
            {
                let c = Connection::open(&aux_p)?;
                fill_big(&c, 1800, 1100)?;
            }
            src.execute(&format!("ATTACH '{}' AS \"a\"\"b\"", aux_p.display()), [])?;
            src.execute_batch("CREATE TEMP TABLE tt(x); INSERT INTO tt VALUES(11),(22);")?;
            let mut dst = Connection::open(dir.join("dst.db"))?;
            {
                let b = Backup::new_with_names(&src, "a\"b", &mut dst, "main")?;
                while matches!(b.step(250)?, StepResult::More) {}
            }
            let d1 = digest(&dst)?;
            let mut dst2 = Connection::open_in_memory()?;
            let r_temp = {
                match Backup::new_with_names(&src, "temp", &mut dst2, "main") {
                    Ok(b) => Ok(sr_str(&b.step(-1))),
                    Err(e) => Err(full(&e)),
                }
            };
            let r_temp = match r_temp {
                Ok(s) => format!("{s}:{:?}", int(&dst2, "SELECT sum(x) FROM main.tt").ok()),
                Err(e) => e,
            };
            let mut dst3 = Connection::open_in_memory()?;
            let r_to_temp = {
                match Backup::new_with_names(&src, "a\"b", &mut dst3, "temp") {
                    Ok(b) => {
                        let s = sr_str(&b.step(400));
                        let s2 = sr_str(&b.step(-1));
                        Ok(format!("{s},{s2}"))
                    }
                    Err(e) => Err(full(&e)),
                }
            };
            let r_to_temp = match r_to_temp {
                Ok(s) => format!("{s}:{:?}", int(&dst3, "SELECT count(*) FROM temp.t").ok()),
                Err(e) => e,
            };
            format!("d1={d1} temp={r_temp} to_temp={r_to_temp}")
        }
        "backup_page_size_512_to_65536_multipiece" => {
            let from = Connection::open(dir.join("from512.db"))?;
            from.execute_batch("PRAGMA page_size=512;")?;
            fill_big(&from, 2500, 1000)?;
            let mut to = Connection::open(dir.join("to65k.db"))?;
            to.execute_batch("PRAGMA page_size=65536; CREATE TABLE old(x); INSERT INTO old VALUES(1);")?;
            let b = Backup::new(&from, &mut to)?;
            let s0 = sr_str(&b.step(1));
            let s1 = sr_str(&b.step(500));
            let mut more = 0;
            while matches!(b.step(1200)?, StepResult::More) {
                more += 1;
            }
            let p = prog_str(b.progress());
            drop(b);
            let ps = int(&to, "PRAGMA page_size")?;
            let ic = text(&to, "PRAGMA integrity_check")?;
            format!("s=({s0},{s1}) more={more} p={p} ps={ps} ic={ic} d={}", digest(&to)?)
        }
        "backup_page_size_65536_to_512_multipiece" => {
            let from = Connection::open(dir.join("from65k.db"))?;
            from.execute_batch("PRAGMA page_size=65536;")?;
            fill_big(&from, 3000, 1100)?;
            let mut to = Connection::open(dir.join("to512.db"))?;
            to.execute_batch("PRAGMA page_size=512; CREATE TABLE old(x); INSERT INTO old VALUES(1);")?;
            let b = Backup::new(&from, &mut to)?;
            let s0 = sr_str(&b.step(1));
            let s1 = sr_str(&b.step(5));
            let mut more = 0;
            while matches!(b.step(10)?, StepResult::More) {
                more += 1;
            }
            let p = prog_str(b.progress());
            drop(b);
            let ps = int(&to, "PRAGMA page_size")?;
            let ic = text(&to, "PRAGMA integrity_check")?;
            format!("s=({s0},{s1}) more={more} p={p} ps={ps} ic={ic} d={}", digest(&to)?)
        }
        "backup_page_size_mismatch_empty_to_nonempty" => {
            let mut out = Vec::new();
            for (kind, ps) in [("mem", 1024), ("mem", 8192), ("file", 1024), ("file", 65536)] {
                let from = if kind == "mem" {
                    Connection::open_in_memory()?
                } else {
                    Connection::open(dir.join(format!("ef-{ps}.db")))?
                };
                from.execute_batch(&format!("PRAGMA page_size={ps};"))?;
                for dst_kind in ["mem_empty", "mem_full", "file_del", "file_wal"] {
                    let mut to = match dst_kind {
                        "mem_empty" => Connection::open_in_memory()?,
                        "mem_full" => {
                            let c = Connection::open_in_memory()?;
                            c.execute_batch("CREATE TABLE x(a); INSERT INTO x VALUES(1);")?;
                            c
                        }
                        "file_del" => {
                            let c = Connection::open(dir.join(format!("d-{kind}-{ps}.db")))?;
                            c.execute_batch("CREATE TABLE x(a); INSERT INTO x VALUES(1);")?;
                            c
                        }
                        _ => {
                            let c = Connection::open(dir.join(format!("w-{kind}-{ps}.db")))?;
                            c.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
                            c.execute_batch("CREATE TABLE x(a); INSERT INTO x VALUES(1);")?;
                            c
                        }
                    };
                    let r = Backup::new(&from, &mut to).and_then(|b| b.step(-1));
                    let sc = int(&to, "SELECT count(*) FROM sqlite_schema")?;
                    out.push(format!("{kind}-{ps}->{dst_kind}:{}:sc={sc}", sr_str(&r)));
                }
            }
            out.join(" ")
        }
        "backup_page_size_mismatch_nonempty_mem_to_mem" => {
            let mut out = Vec::new();
            for ps in [512, 1024, 8192, 65536] {
                let from = Connection::open_in_memory()?;
                from.execute_batch(&format!("PRAGMA page_size={ps}; CREATE TABLE t(a); INSERT INTO t VALUES(7);"))?;
                for empty in [true, false] {
                    let mut to = Connection::open_in_memory()?;
                    if !empty {
                        to.execute_batch("CREATE TABLE old(z); INSERT INTO old VALUES(9);")?;
                    }
                    let r = Backup::new(&from, &mut to).and_then(|b| b.step(-1));
                    let tps = int(&to, "PRAGMA page_size")?;
                    let sc = int(&to, "SELECT count(*) FROM sqlite_schema")?;
                    out.push(format!("{ps}:e={empty}:{}:tps={tps}:sc={sc}", sr_str(&r)));
                }
            }
            out.join(" ")
        }
        "backup_page_size_mismatch_file_nonempty_wal_and_del" => {
            let from = Connection::open(dir.join("from512.db"))?;
            from.execute_batch("PRAGMA page_size=512;")?;
            fill_big(&from, 1800, 1000)?;
            let mut out = Vec::new();
            for mode in ["DELETE", "WAL"] {
                let mut to = Connection::open(dir.join(format!("to_{mode}.db")))?;
                to.query_row(&format!("PRAGMA journal_mode={mode}"), [], |_| Ok(()))?;
                to.execute_batch("PRAGMA page_size=65536; CREATE TABLE old(x); INSERT INTO old VALUES(1);")?;
                let r = Backup::new(&from, &mut to).and_then(|b| {
                    let s1 = sr_str(&b.step(400));
                    let s2 = sr_str(&b.step(-1));
                    Ok(format!("{s1},{s2}"))
                });
                let ps = int(&to, "PRAGMA page_size")?;
                let ic = text(&to, "PRAGMA integrity_check")?;
                out.push(format!("{mode}:{}:ps={ps}:ic={ic}", match r { Ok(s) => s, Err(e) => full(&e) }));
            }
            out.join(" ")
        }
        "backup_empty_0_page_to_wal_same_and_diff_page_size" => {
            let mut out = Vec::new();
            for ps in [1024, 4096] {
                let from = Connection::open(dir.join(format!("e_{ps}.db")))?;
                from.execute_batch(&format!("PRAGMA page_size={ps};"))?;
                let mut to = Connection::open(dir.join(format!("w_{ps}.db")))?;
                to.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
                to.execute_batch("CREATE TABLE x(a); INSERT INTO x VALUES(1);")?;
                let r = Backup::new(&from, &mut to).and_then(|b| b.step(-1));
                let sc = int(&to, "SELECT count(*) FROM sqlite_schema")?;
                out.push(format!("{ps}:{}:sc={sc}", sr_str(&r)));
            }
            out.join(" ")
        }
        "backup_wal_to_delete_and_delete_to_wal" => {
            let w = Connection::open(dir.join("wal.db"))?;
            w.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
            w.execute_batch("PRAGMA wal_autocheckpoint=0;")?;
            fill_big(&w, 2500, 1100)?;
            let mut d = Connection::open(dir.join("del.db"))?;
            d.execute_batch("CREATE TABLE old(a); INSERT INTO old VALUES(1);")?;
            {
                let b = Backup::new(&w, &mut d)?;
                while matches!(b.step(350)?, StepResult::More) {}
            }
            let jm1 = text(&d, "PRAGMA journal_mode")?;
            let ic1 = text(&d, "PRAGMA integrity_check")?;
            let dig1 = digest(&d)?;
            d.execute("INSERT INTO t VALUES(9999, zeroblob(100))", [])?;
            let mut w2 = Connection::open(dir.join("wal2.db"))?;
            w2.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
            w2.execute_batch("CREATE TABLE old(a); INSERT INTO old VALUES(1);")?;
            {
                let b = Backup::new(&d, &mut w2)?;
                while matches!(b.step(350)?, StepResult::More) {}
            }
            let jm2 = text(&w2, "PRAGMA journal_mode")?;
            let ic2 = text(&w2, "PRAGMA integrity_check")?;
            let dig2 = digest(&w2)?;
            format!("jm=({jm1},{jm2}) ic=({ic1},{ic2}) d=({dig1},{dig2})")
        }
        "backup_wal_to_memory_and_memory_to_wal" => {
            let w = Connection::open(dir.join("w.db"))?;
            w.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
            w.execute_batch("PRAGMA wal_autocheckpoint=0;")?;
            fill_big(&w, 2200, 1100)?;
            let mut m = Connection::open_in_memory()?;
            {
                let b = Backup::new(&w, &mut m)?;
                while matches!(b.step(300)?, StepResult::More) {}
            }
            let dm = digest(&m)?;
            m.execute("INSERT INTO t VALUES(8888, zeroblob(50))", [])?;
            let mut w2 = Connection::open(dir.join("w2.db"))?;
            w2.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
            w2.execute_batch("CREATE TABLE old(a); INSERT INTO old VALUES(1);")?;
            {
                let b = Backup::new(&m, &mut w2)?;
                while matches!(b.step(300)?, StepResult::More) {}
            }
            let jm = text(&w2, "PRAGMA journal_mode")?;
            let dw2 = digest(&w2)?;
            format!("dm={dm} jm={jm} dw2={dw2}")
        }
        "backup_same_conn_source_write_mid_backup_file" => {
            let from = Connection::open(dir.join("from.db"))?;
            fill_big(&from, 2500, 1100)?;
            let mut to = Connection::open(dir.join("to.db"))?;
            let b = Backup::new(&from, &mut to)?;
            let s1 = sr_str(&b.step(300));
            let p1 = prog_str(b.progress());
            from.execute("UPDATE t SET b = zeroblob(1100) || x'abcd' WHERE id = 1", [])?;
            from.execute("INSERT INTO t VALUES(9001, zeroblob(1200))", [])?;
            let s2 = sr_str(&b.step(100));
            let p2 = prog_str(b.progress());
            let s3 = sr_str(&b.step(500));
            let p3 = prog_str(b.progress());
            let s4 = sr_str(&b.step(-1));
            let p4 = prog_str(b.progress());
            drop(b);
            format!("s=({s1},{s2},{s3},{s4}) p=({p1},{p2},{p3},{p4}) d=({},{})", digest(&from)?, digest(&to)?)
        }
        "backup_same_conn_source_write_mid_backup_mem" => {
            let from = Connection::open_in_memory()?;
            fill_big(&from, 2500, 1100)?;
            let mut to = Connection::open_in_memory()?;
            let b = Backup::new(&from, &mut to)?;
            let s1 = sr_str(&b.step(300));
            let p1 = prog_str(b.progress());
            from.execute("UPDATE t SET b = x'deadbeef' WHERE id = 1", [])?;
            from.execute("INSERT INTO t VALUES(9002, zeroblob(1200))", [])?;
            let s2 = sr_str(&b.step(100));
            let p2 = prog_str(b.progress());
            let s3 = sr_str(&b.step(-1));
            let p3 = prog_str(b.progress());
            drop(b);
            format!("s=({s1},{s2},{s3}) p=({p1},{p2},{p3}) d=({},{})", digest(&from)?, digest(&to)?)
        }
        "backup_other_conn_shrinks_source_vacuum" => {
            let p = dir.join("shrink.db");
            let from = Connection::open(&p)?;
            fill_big(&from, 2500, 1100)?;
            let other = Connection::open(&p)?;
            let mut to = Connection::open_in_memory()?;
            let b = Backup::new(&from, &mut to)?;
            let s1 = sr_str(&b.step(300));
            let p1 = prog_str(b.progress());
            other.execute_batch("DELETE FROM t WHERE id > 5; VACUUM;")?;
            let s2 = sr_str(&b.step(3));
            let p2 = prog_str(b.progress());
            let s3 = sr_str(&b.step(5));
            let p3 = prog_str(b.progress());
            let s4 = sr_str(&b.step(-1));
            let p4 = prog_str(b.progress());
            drop(b);
            format!("s=({s1},{s2},{s3},{s4}) p=({p1},{p2},{p3},{p4}) d=({},{})", digest(&from)?, digest(&to)?)
        }
        "backup_other_conn_grows_source_multipiece" => {
            let p = dir.join("grow.db");
            let from = Connection::open(&p)?;
            fill_big(&from, 200, 1100)?;
            let other = Connection::open(&p)?;
            let mut to = Connection::open_in_memory()?;
            let b = Backup::new(&from, &mut to)?;
            let s1 = sr_str(&b.step(40));
            let p1 = prog_str(b.progress());
            other.execute_batch(
                "BEGIN;
                 WITH RECURSIVE r(i) AS (SELECT 202 UNION ALL SELECT i+1 FROM r WHERE i<=2500)
                 INSERT INTO t SELECT i, zeroblob(1100) FROM r;
                 COMMIT;",
            )?;
            let s2 = sr_str(&b.step(200));
            let p2 = prog_str(b.progress());
            let s3 = sr_str(&b.step(300));
            let p3 = prog_str(b.progress());
            let s4 = sr_str(&b.step(-1));
            let p4 = prog_str(b.progress());
            drop(b);
            format!("s=({s1},{s2},{s3},{s4}) p=({p1},{p2},{p3},{p4}) d=({},{})", digest(&from)?, digest(&to)?)
        }
        "backup_kept_false_source_in_begin_other_writes" => {
            let p = dir.join("begin.db");
            let from = Connection::open(&p)?;
            fill_big(&from, 2500, 1100)?;
            let other = Connection::open(&p)?;
            let mut to = Connection::open_in_memory()?;
            from.execute_batch("BEGIN")?;
            let b = Backup::new(&from, &mut to)?;
            let s1 = sr_str(&b.step(300));
            other.execute("INSERT INTO t VALUES(9999, zeroblob(1100))", [])?;
            let s2 = sr_str(&b.step(300));
            let s3 = sr_str(&b.step(-1));
            drop(b);
            from.execute_batch("COMMIT")?;
            format!("s=({s1},{s2},{s3}) d=({},{})", digest(&from)?, digest(&to)?)
        }
        "backup_destination_busy_then_retry_multipiece" => {
            let from = Connection::open(dir.join("from.db"))?;
            fill_big(&from, 2500, 1100)?;
            let to_p = dir.join("to.db");
            let mut to = Connection::open(&to_p)?;
            to.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB); INSERT INTO t VALUES(1, x'01');")?;
            let other = Connection::open(&to_p)?;
            other.execute_batch("BEGIN; SELECT count(*) FROM t;")?;
            let b = Backup::new(&from, &mut to)?;
            let s1 = sr_str(&b.step(500));
            let s2 = sr_str(&b.step(-1));
            other.execute_batch("COMMIT")?;
            let s3 = sr_str(&b.step(500));
            let s4 = sr_str(&b.step(-1));
            drop(b);
            format!("s=({s1},{s2},{s3},{s4}) d={}", digest(&to)?)
        }
        "backup_destination_busy_then_source_changes" => {
            let from_p = dir.join("from.db");
            let from = Connection::open(&from_p)?;
            fill_big(&from, 2500, 1100)?;
            let to_p = dir.join("to.db");
            let mut to = Connection::open(&to_p)?;
            to.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB); INSERT INTO t VALUES(1, x'01');")?;
            let other = Connection::open(&to_p)?;
            other.execute_batch("BEGIN IMMEDIATE")?;
            let b = Backup::new(&from, &mut to)?;
            let s1 = sr_str(&b.step(500));
            from.execute("INSERT INTO t VALUES(7777, x'cafe')", [])?;
            other.execute_batch("COMMIT")?;
            let s2 = sr_str(&b.step(500));
            let s3 = sr_str(&b.step(-1));
            drop(b);
            format!("s=({s1},{s2},{s3}) d=({},{})", digest(&from)?, digest(&to)?)
        }
        "backup_destination_busy_timeout_waits_for_release" => {
            let from = Connection::open(dir.join("from.db"))?;
            fill_big(&from, 2200, 1100)?;
            let to_p = dir.join("to.db");
            let mut to = Connection::open(&to_p)?;
            to.busy_timeout(Duration::from_millis(2000))?;
            to.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB); INSERT INTO t VALUES(1, x'01');")?;
            let other = Connection::open(&to_p)?;
            other.execute_batch("BEGIN; SELECT count(*) FROM t;")?;
            let h = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(80));
                other.execute_batch("COMMIT").unwrap();
            });
            let b = Backup::new(&from, &mut to)?;
            let s1 = sr_str(&b.step(500));
            let s2 = sr_str(&b.step(-1));
            drop(b);
            h.join().unwrap();
            format!("s=({s1},{s2}) d={}", digest(&to)?)
        }
        "backup_destination_readonly_open" => {
            let from = Connection::open_in_memory()?;
            fill_big(&from, 10, 500)?;
            let to_p = dir.join("ro.db");
            {
                let c = Connection::open(&to_p)?;
                c.execute_batch("CREATE TABLE x(a); INSERT INTO x VALUES(1);")?;
            }
            let mut to = Connection::open_with_flags(&to_p, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let r = match Backup::new(&from, &mut to) {
                Ok(b) => {
                    let s = sr_str(&b.step(-1));
                    format!("step:{s}")
                }
                Err(e) => format!("init:{}", full(&e)),
            };
            r
        }
        "backup_destination_in_active_transaction" => {
            let from = Connection::open_in_memory()?;
            fill_big(&from, 10, 500)?;
            let mut to = Connection::open_in_memory()?;
            to.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB); BEGIN; INSERT INTO t VALUES(1, x'01');")?;
            let r = match Backup::new(&from, &mut to) {
                Ok(b) => {
                    let s = sr_str(&b.step(-1));
                    format!("step:{s}")
                }
                Err(e) => format!("init:{}", full(&e)),
            };
            format!("{r} ac={}", to.is_autocommit())
        }
        "backup_from_writable_schema_damaged_sql" => {
            let from = Connection::open(dir.join("dmg.db"))?;
            fill_big(&from, 1800, 1100)?;
            from.execute_batch("PRAGMA writable_schema=ON; UPDATE sqlite_schema SET sql='CREATE TABLE t(broken' WHERE name='t';")?;
            // Reopen from so sqlite_schema error is seen if serialized, or test directly
            let from2 = Connection::open(dir.join("dmg.db"))?;
            let mut to = Connection::open(dir.join("dst.db"))?;
            let r = Backup::new(&from2, &mut to).and_then(|b| {
                let s1 = sr_str(&b.step(300));
                let s2 = sr_str(&b.step(-1));
                Ok(format!("{s1},{s2}"))
            });
            let r2 = match r {
                Ok(s) => s,
                Err(e) => full(&e),
            };
            let cnt = to.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get::<_, i64>(0));
            format!("r={r2} sc={}", val(cnt))
        }
        "backup_large_schema_spanning_multiple_pages" => {
            let from = Connection::open(dir.join("lschema.db"))?;
            from.execute_batch("PRAGMA page_size=512;")?;
            let mut ddl = String::from("BEGIN;");
            for i in 0..80 {
                ddl.push_str(&format!(
                    "CREATE TABLE tbl_{i}(id INTEGER PRIMARY KEY, col_a TEXT, col_b BLOB, col_c INTEGER DEFAULT {i});
                     CREATE INDEX idx_{i} ON tbl_{i}(col_a, col_c);"
                ));
            }
            ddl.push_str("INSERT INTO tbl_79 VALUES(1, 'hello', zeroblob(2000), 79); COMMIT;");
            from.execute_batch(&ddl)?;
            let mut to = Connection::open(dir.join("lschema_to.db"))?;
            {
                let b = Backup::new(&from, &mut to)?;
                while matches!(b.step(50)?, StepResult::More) {}
            }
            let ic = text(&to, "PRAGMA integrity_check")?;
            let sc = int(&to, "SELECT count(*) FROM sqlite_schema")?;
            let v = text(&to, "SELECT col_a FROM tbl_79 WHERE id=1")?;
            format!("ic={ic} sc={sc} v={v}")
        }
        "backup_metadata_user_version_app_id_autovacuum_freelist" => {
            let from = Connection::open(dir.join("meta.db"))?;
            from.execute_batch(
                "PRAGMA auto_vacuum=FULL;
                 PRAGMA user_version=42;
                 PRAGMA application_id=305419896;",
            )?;
            fill_big(&from, 2500, 1100)?;
            from.execute("DELETE FROM t WHERE id % 2 = 0", [])?;
            let mut to = Connection::open(dir.join("meta_to.db"))?;
            {
                let b = Backup::new(&from, &mut to)?;
                while matches!(b.step(400)?, StepResult::More) {}
            }
            let uv = int(&to, "PRAGMA user_version")?;
            let aid = int(&to, "PRAGMA application_id")?;
            let av = int(&to, "PRAGMA auto_vacuum")?;
            let fl = int(&to, "PRAGMA freelist_count")?;
            let ic = text(&to, "PRAGMA integrity_check")?;
            format!("uv={uv} aid={aid} av={av} fl={fl} ic={ic} d={}", digest(&to)?)
        }
        "backup_run_to_completion_and_conn_backup" => {
            static CALLS: AtomicUsize = AtomicUsize::new(0);
            CALLS.store(0, Ordering::SeqCst);
            fn cb(p: Progress) {
                let _ = (p.remaining, p.pagecount);
                CALLS.fetch_add(1, Ordering::SeqCst);
            }
            let from = Connection::open(dir.join("from.db"))?;
            fill_big(&from, 2200, 1100)?;
            let mut to = Connection::open_in_memory()?;
            {
                let b = Backup::new(&from, &mut to)?;
                b.run_to_completion(500, Duration::from_millis(1), Some(cb))?;
            }
            let c1 = CALLS.load(Ordering::SeqCst);
            let dst_p = dir.join("conn_bk.db");
            let c2 = AtomicUsize::new(0);
            from.backup("main", &dst_p, Some(|_: Progress| {
                c2.fetch_add(1, Ordering::SeqCst);
            }))?;
            let dst = Connection::open(&dst_p)?;
            format!("c1={c1} c2={} d=({},{})", c2.load(Ordering::SeqCst), digest(&to)?, digest(&dst)?)
        }
        "backup_non_existent_db_name" => {
            let from = Connection::open_in_memory()?;
            from.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES(1);")?;
            let mut to = Connection::open_in_memory()?;
            let r1 = Backup::new_with_names(&from, "missing", &mut to, "main")
                .map(|_| "ok".to_string())
                .unwrap_or_else(|e| full(&e));
            let r2 = Backup::new_with_names(&from, "main", &mut to, "missing")
                .map(|_| "ok".to_string())
                .unwrap_or_else(|e| full(&e));
            format!("r1={r1} r2={r2}")
        }
        "backup_two_backups_concurrent_same_source" => {
            let from = Connection::open(dir.join("from.db"))?;
            fill_big(&from, 2400, 1100)?;
            let mut to1 = Connection::open_in_memory()?;
            let mut to2 = Connection::open_in_memory()?;
            {
                let b1 = Backup::new(&from, &mut to1)?;
                let b2 = Backup::new(&from, &mut to2)?;
                loop {
                    let r1 = b1.step(200)?;
                    let r2 = b2.step(250)?;
                    if matches!(r1, StepResult::Done) && matches!(r2, StepResult::Done) {
                        break;
                    }
                }
            }
            format!("d1={} d2={}", digest(&to1)?, digest(&to2)?)
        }
        "backup_from_1_page_and_2_page_dbs" => {
            let mut out = Vec::new();
            for ps in [512, 4096, 65536] {
                for rows_n in [1, 20] {
                    let from = Connection::open_in_memory()?;
                    from.execute_batch(&format!("PRAGMA page_size={ps};"))?;
                    fill_big(&from, rows_n, 400)?;
                    let pc = int(&from, "PRAGMA page_count")?;
                    let mut to1 = Connection::open_in_memory()?;
                    let b1 = Backup::new(&from, &mut to1)?;
                    let mut steps = 0;
                    while matches!(b1.step(1)?, StepResult::More) {
                        steps += 1;
                    }
                    drop(b1);
                    let mut to2 = Connection::open_in_memory()?;
                    let b2 = Backup::new(&from, &mut to2)?;
                    let s = sr_str(&b2.step(-1));
                    drop(b2);
                    out.push(format!("{ps}/{rows_n}(pc={pc}):steps={steps},s={s}:{}", digest(&to1)? == digest(&to2)?));
                }
            }
            out.join(" ")
        }
        "backup_over_1gib_lock_byte_page_mismatched" => {
            const PAGE: u64 = 65536;
            const PAGES: u32 = (1 << 14) + 3; // 1 GiB + 3 pages (crosses 0x4000_0000 lock byte)
            let last = u64::from(PAGES - 1) * PAGE;
            let fp = dir.join("big_from.db");
            let tp = dir.join("big_to.db");
            {
                let c = Connection::open(&fp)?;
                c.execute_batch("PRAGMA page_size=65536; CREATE TABLE t(x); INSERT INTO t VALUES(1),(2);")?;
            }
            {
                let mut f = OpenOptions::new().read(true).write(true).open(&fp).unwrap();
                f.set_len(last + PAGE).unwrap();
                f.seek(SeekFrom::Start(28)).unwrap();
                f.write_all(&PAGES.to_be_bytes()).unwrap();
                f.seek(SeekFrom::Start(last)).unwrap();
                f.write_all(b"end-marker-1gib").unwrap();
            }
            let from = Connection::open(&fp)?;
            let mut to = Connection::open(&tp)?;
            to.execute_batch("PRAGMA synchronous=off; PRAGMA journal_mode=off; PRAGMA page_size=4096;")?;
            let (s1, p1, s2, p2);
            {
                let b = Backup::new(&from, &mut to)?;
                s1 = sr_str(&b.step(5));
                p1 = prog_str(b.progress());
                s2 = sr_str(&b.step(-1));
                p2 = prog_str(b.progress());
            }
            let sum = int(&to, "SELECT sum(x) FROM t")?;
            let ps = int(&to, "PRAGMA page_size")?;
            drop((from, to));
            let mut tf = fs::File::open(&tp).unwrap();
            let tlen = tf.metadata().unwrap().len();
            tf.seek(SeekFrom::Start(last)).unwrap();
            let mut buf = [0u8; 15];
            tf.read_exact(&mut buf).unwrap();
            drop(tf);
            let _ = fs::remove_file(&fp);
            let _ = fs::remove_file(&tp);
            format!("s=({s1},{s2}) p=({p1},{p2}) sum={sum} ps={ps} len={tlen} tail={}", String::from_utf8_lossy(&buf))
        }
        "backup_from_with_busy_handler_refused" => {
            let fp = dir.join("from.db");
            let mut from = Connection::open(&fp)?;
            fill_big(&from, 100, 1000)?;
            let other = Connection::open(&fp)?;
            other.execute_batch("BEGIN EXCLUSIVE")?;
            let calls = std::sync::Arc::new(AtomicUsize::new(0));
            let c2 = calls.clone();
            from.busy_handler(Some(move |_| {
                c2.fetch_add(1, Ordering::SeqCst);
                false
            }))?;
            let mut to = Connection::open_in_memory()?;
            let r = match Backup::new(&from, &mut to) {
                Ok(b) => format!("step:{}", sr_str(&b.step(-1))),
                Err(e) => format!("init:{}", full(&e)),
            };
            format!("{r} calls>0={}", calls.load(Ordering::SeqCst) > 0)
        }
        "backup_to_with_busy_handler_refused" => {
            let from = Connection::open_in_memory()?;
            fill_big(&from, 100, 1000)?;
            let tp = dir.join("to.db");
            let mut to = Connection::open(&tp)?;
            to.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES(1);")?;
            let other = Connection::open(&tp)?;
            other.execute_batch("BEGIN EXCLUSIVE")?;
            let calls = std::sync::Arc::new(AtomicUsize::new(0));
            let c2 = calls.clone();
            to.busy_handler(Some(move |_| {
                let n = c2.fetch_add(1, Ordering::SeqCst);
                n < 2
            }))?;
            let b = Backup::new(&from, &mut to)?;
            let s = sr_str(&b.step(-1));
            format!("s={s} calls={}", calls.load(Ordering::SeqCst))
        }
        "backup_bidirectional_two_connections" => {
            let p1 = dir.join("d1.db");
            let p2 = dir.join("d2.db");
            let mut c1 = Connection::open(&p1)?;
            fill_big(&c1, 50, 1000)?;
            let mut c2 = Connection::open(&p2)?;
            fill_big(&c2, 50, 1000)?;
            let b1 = Backup::new(&c1, &mut c2)?;
            let s1 = sr_str(&b1.step(2));
            // Drop b1 after checking locked status of c2 from a third handle
            let c2_other = Connection::open(&p2)?;
            let q = val(c2_other.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)));
            drop(b1);
            let b2 = Backup::new(&c2, &mut c1)?;
            let s2 = sr_str(&b2.step(-1));
            format!("s1={s1} q={q} s2={s2}")
        }
        "backup_source_with_encoding_utf16" => {
            let mut out = Vec::new();
            for enc in ["UTF-16le", "UTF-16be"] {
                let from = Connection::open(dir.join(format!("{enc}.db")))?;
                from.execute_batch(&format!("PRAGMA encoding='{enc}';"))?;
                from.execute_batch(
                    "CREATE TABLE t(id INTEGER PRIMARY KEY, s TEXT, b BLOB);
                     BEGIN;
                     WITH RECURSIVE r(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM r WHERE i<=1800)
                     INSERT INTO t SELECT i, 'αβγ-'||i, zeroblob(1100) FROM r;
                     COMMIT;",
                )?;
                let mut to = Connection::open(dir.join(format!("{enc}_to.db")))?;
                {
                    let b = Backup::new(&from, &mut to)?;
                    while matches!(b.step(250)?, StepResult::More) {}
                }
                let e = text(&to, "PRAGMA encoding")?;
                let row: (i64, String) = to.query_row("SELECT count(*), max(s) FROM t", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
                out.push(format!("{enc}->({e},{},{})", row.0, row.1));
            }
            out.join(" ")
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}
