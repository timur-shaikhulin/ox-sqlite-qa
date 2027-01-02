use crate::util::{full, int, memory, val};
use fallible_streaming_iterator::FallibleStreamingIterator;
use rusqlite::backup::Backup;
use rusqlite::hooks::Wal;
use rusqlite::session::{Changegroup, Changeset, ConflictAction, ConflictType, Session};
use rusqlite::{Connection, OpenFlags, Result};
use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

pub const CASES: &[&str] = &[
    "conn_per_conn_concurrent_wal",
    "conn_busy_timeout_and_interrupt",
    "conn_exclusive_vacuum_backup_beside_readers",
    "conn_backup_concurrent_writer_and_steps",
    "conn_shared_cache_and_uri_percent",
    "conn_shared_memory_flag_and_reattach",
    "conn_wal_hook_and_progress",
    "conn_large_utf16_serialize_session",
    "conn_25_connections_autocommit",
];

fn has_changes(cs: &Changeset) -> Result<bool> {
    let mut it = cs.iter()?;
    Ok(it.next()?.is_some())
}

fn count_sum(c: &Connection) -> String {
    match c.query_row("SELECT count(*), coalesce(sum(x), 0) FROM t", [], |r| {
        Ok(format!("{}:{}", r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
    }) {
        Ok(s) => s,
        Err(e) => full(&e),
    }
}

pub fn run(case: &str, dir: &Path) -> Result<Option<String>> {
    let out = match case {
        "conn_per_conn_concurrent_wal" => {
            let db = dir.join("wal.db");
            let c1 = Connection::open(&db)?;
            c1.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(x INT); INSERT INTO t VALUES (1);")?;
            let c2 = Connection::open(&db)?;
            c1.busy_timeout(Duration::ZERO)?;
            c2.busy_timeout(Duration::ZERO)?;

            c1.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (2);")?;
            let db2 = db.clone();
            let s1 = std::thread::spawn(move || {
                let c = Connection::open(&db2).unwrap();
                c.busy_timeout(Duration::ZERO).unwrap();
                count_sum(&c)
            })
            .join()
            .unwrap();
            let s2_before = count_sum(&c2);
            c1.execute_batch("COMMIT;")?;
            let s2_after = count_sum(&c2);

            c2.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (4);")?;
            let s1_during = count_sum(&c1);
            let w1_busy = val(c1.execute("INSERT INTO t VALUES (5)", []));
            c2.execute_batch("COMMIT;")?;
            let w1_ok = val(c1.execute("INSERT INTO t VALUES (5)", []));
            let final_1 = count_sum(&c1);
            let final_2 = count_sum(&c2);
            format!(
                "s1={s1} s2_before={s2_before} s2_after={s2_after} s1_during={s1_during} w1_busy={w1_busy} w1_ok={w1_ok} final={final_1}/{final_2}"
            )
        }
        "conn_busy_timeout_and_interrupt" => {
            let db = dir.join("bt.db");
            let c1 = Connection::open(&db)?;
            c1.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (1);")?;
            let c2 = Connection::open(&db)?;
            c2.busy_timeout(Duration::from_millis(2000))?;
            let ih = c2.get_interrupt_handle();

            // Case A: interrupt while waiting on busy_timeout
            c1.execute_batch("BEGIN EXCLUSIVE; INSERT INTO t VALUES (10);")?;
            let (tx, rx) = mpsc::channel();
            let t = std::thread::spawn(move || {
                tx.send(()).unwrap();
                let r = val(c2.execute("INSERT INTO t VALUES (20)", []));
                (c2, r)
            });
            rx.recv().unwrap();
            std::thread::sleep(Duration::from_millis(80));
            ih.interrupt();
            let (c2, r_int) = t.join().unwrap();
            c1.execute_batch("COMMIT;")?;

            // Case B: busy_timeout succeeds once writer commits
            c1.execute_batch("BEGIN EXCLUSIVE; INSERT INTO t VALUES (30);")?;
            let (tx2, rx2) = mpsc::channel();
            let t2 = std::thread::spawn(move || {
                c2.busy_timeout(Duration::from_millis(1500)).unwrap();
                tx2.send(()).unwrap();
                let r = val(c2.execute("INSERT INTO t VALUES (40)", []));
                (c2, r)
            });
            rx2.recv().unwrap();
            std::thread::sleep(Duration::from_millis(80));
            c1.execute_batch("COMMIT;")?;
            let (c2, r_wait) = t2.join().unwrap();
            let fin = count_sum(&c2);
            format!("int={r_int} wait={r_wait} fin={fin}")
        }
        "conn_exclusive_vacuum_backup_beside_readers" => {
            let mut parts = Vec::new();
            for op in ["excl", "vacuum", "backup"] {
                let db = dir.join(format!("op_{op}.db"));
                let c1 = Connection::open(&db)?;
                c1.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (1);")?;
                let c2 = Connection::open(&db)?;
                c2.execute_batch("BEGIN; SELECT count(*) FROM t;")?;
                c1.busy_timeout(Duration::from_millis(1500))?;
                let (tx, rx) = mpsc::channel();
                let t = std::thread::spawn(move || {
                    rx.recv().unwrap();
                    std::thread::sleep(Duration::from_millis(80));
                    c2.execute_batch("COMMIT;").unwrap();
                    c2
                });
                tx.send(()).unwrap();
                let res = match op {
                    "excl" => val(c1.execute_batch("BEGIN EXCLUSIVE; INSERT INTO t VALUES (2); COMMIT;")),
                    "vacuum" => val(c1.execute_batch("VACUUM; INSERT INTO t VALUES (2);")),
                    _ => {
                        let dst_p = dir.join(format!("dst_{op}.db"));
                        let mut dst = Connection::open(&dst_p)?;
                        dst.busy_timeout(Duration::from_millis(1500))?;
                        let r = Backup::new(&c1, &mut dst)
                            .and_then(|b| b.run_to_completion(10, Duration::from_millis(5), None));
                        val(r)
                    }
                };
                let c2 = t.join().unwrap();
                parts.push(format!("{op}=({res},{})", count_sum(&c2)));
            }

            // Refused COMMIT followed by another reader and retry (#172 variant)
            let db172 = dir.join("r172.db");
            let w = Connection::open(&db172)?;
            w.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (1);")?;
            let r1 = Connection::open(&db172)?;
            let r2 = Connection::open(&db172)?;
            w.busy_timeout(Duration::ZERO)?;
            r1.execute_batch("BEGIN; SELECT count(*) FROM t;")?;
            w.execute_batch("BEGIN; INSERT INTO t VALUES (2);")?;
            let c_busy = val(w.execute_batch("COMMIT;"));
            let r2_cnt = count_sum(&r2);
            r1.execute_batch("COMMIT;")?;
            let c_ok = val(w.execute_batch("COMMIT;"));
            parts.push(format!("c172=({c_busy},r2={r2_cnt},{c_ok},{})", count_sum(&r2)));
            parts.join(" ; ")
        }
        "conn_backup_concurrent_writer_and_steps" => {
            let mut parts = Vec::new();
            for mode in ["WAL", "DELETE"] {
                let src_p = dir.join(format!("bsrc_{mode}.db"));
                let dst_p = dir.join(format!("bdst_{mode}.db"));
                let src = Connection::open(&src_p)?;
                src.execute_batch(&format!(
                    "PRAGMA journal_mode={mode};
                     CREATE TABLE t(id INTEGER PRIMARY KEY, x INT, b BLOB);
                     WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<=200)
                     INSERT INTO t SELECT i, i, zeroblob(1500) FROM n;"
                ))?;
                let writer = Connection::open(&src_p)?;
                writer.busy_timeout(Duration::from_millis(2000))?;
                let mut dst = Connection::open(&dst_p)?;
                let bk = Backup::new(&src, &mut dst)?;
                let s1 = val(bk.step(3));
                writer.execute_batch("INSERT INTO t VALUES (901, 901, zeroblob(1500));")?;
                let s2 = val(bk.step(3));
                writer.execute_batch("INSERT INTO t VALUES (902, 902, zeroblob(1500));")?;
                let rest = val(bk.run_to_completion(5, Duration::from_millis(2), None));
                drop(bk);
                let ic: String = dst.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
                let d_cnt = count_sum(&dst);
                let s_cnt = count_sum(&writer);
                parts.push(format!("{mode}:s1={s1},s2={s2},rest={rest},ic={ic},dst={d_cnt},src={s_cnt}"));
            }
            parts.join(" ; ")
        }
        "conn_shared_cache_and_uri_percent" => {
            let mut parts = Vec::new();
            let p1 = dir.join("sc1.db");
            let u_sc = format!("file:{}?mode=rwc&cache=shared", p1.display());
            let c1 = Connection::open_with_flags(&u_sc, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_URI)?;
            let c2 = Connection::open_with_flags(&u_sc, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_URI)?;
            c1.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (1);")?;
            c2.execute_batch("PRAGMA read_uncommitted = ON;")?;
            c1.execute_batch("BEGIN; INSERT INTO t VALUES (2);")?;
            let ru = count_sum(&c2);
            c1.execute_batch("COMMIT;")?;
            parts.push(format!("sc_ru={ru}"));

            // Percent-encoded non-cache parameter
            let p2 = dir.join("pct.db");
            let u_pct = format!("file:{}?mode=rwc&note=a%20b", p2.display());
            let a = Connection::open_with_flags(&u_pct, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_URI)?;
            let b = Connection::open_with_flags(&u_pct, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_URI)?;
            a.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (7);")?;
            let b_cnt = count_sum(&b);
            parts.push(format!("pct={b_cnt}"));
            parts.join(" ; ")
        }
        "conn_shared_memory_flag_and_reattach" => {
            let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_MEMORY
                | OpenFlags::SQLITE_OPEN_SHARED_CACHE;
            let m1 = Connection::open_with_flags("bare_mem_name", flags)?;
            let m2 = Connection::open_with_flags("bare_mem_name", flags)?;
            m1.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (11);")?;
            let r_bare = count_sum(&m2);

            // Shared memory database attached -> detached -> attached by another connection
            let db_a = dir.join("ma.db");
            let db_b = dir.join("mb.db");
            let ca = Connection::open(&db_a)?;
            let cb = Connection::open(&db_b)?;
            let uri = "file:reatt_m?mode=memory&cache=shared";
            ca.execute_batch(&format!("/* lead comment */ ATTACH '{uri}' AS s; CREATE TABLE s.u(x INT); INSERT INTO s.u VALUES (5);"))?;
            let a_cnt: i64 = ca.query_row("SELECT sum(x) FROM s.u", [], |r| r.get(0))?;
            // Failed attach does not lock the name; after detach, cb can attach it
            let _ = ca.execute("ATTACH ?1 AS main", [uri]);
            ca.execute_batch("DETACH s;")?;
            let b_att = val(cb.execute("ATTACH ?1 AS s2", [uri]));
            let b_tbl = val(cb.execute_batch("CREATE TABLE s2.v(x INT); INSERT INTO s2.v VALUES (9);"));
            let b_cnt = val(cb.query_row("SELECT sum(x) FROM s2.v", [], |r| r.get::<_, i64>(0)));
            format!("bare={r_bare} a_cnt={a_cnt} b_att={b_att} b_tbl={b_tbl} b_cnt={b_cnt}")
        }
        "conn_wal_hook_and_progress" => {
            let db = dir.join("wh.db");
            let mut c = Connection::open(&db)?;
            c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; CREATE TABLE t(x INT);")?;
            let total_pages = Arc::new(AtomicI32::new(0));
            let hook_calls = Arc::new(AtomicI32::new(0));
            let tp = total_pages.clone();
            let hc = hook_calls.clone();
            c.wal_hook(Some(move |wal: &mut Wal, pages: i32| {
                hc.fetch_add(1, Ordering::Relaxed);
                tp.fetch_add(pages, Ordering::Relaxed);
                if pages >= 2 {
                    wal.checkpoint()?;
                }
                Ok(())
            }))?;
            for i in 0..5 {
                c.execute("INSERT INTO t VALUES (?1)", [i])?;
            }
            let hc_n = hook_calls.load(Ordering::Relaxed);
            let tp_n = total_pages.load(Ordering::Relaxed);

            // Progress handler during busy wait on separate connections
            let db2 = dir.join("prog.db");
            let c1 = Connection::open(&db2)?;
            c1.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (1);")?;
            let mut c2 = Connection::open(&db2)?;
            c2.busy_timeout(Duration::from_millis(600))?;
            let prog_hits = Arc::new(AtomicBool::new(false));
            let ph = prog_hits.clone();
            c2.progress_handler(1, Some(move || {
                ph.store(true, Ordering::Relaxed);
                false
            }))?;
            c1.execute_batch("BEGIN EXCLUSIVE; INSERT INTO t VALUES (2);")?;
            let t = std::thread::spawn(move || {
                let r = val(c2.execute("INSERT INTO t VALUES (3)", []));
                (c2, r)
            });
            std::thread::sleep(Duration::from_millis(80));
            c1.execute_batch("COMMIT;")?;
            let (c2, prog_r) = t.join().unwrap();
            let sum = count_sum(&c2);
            format!("hc={hc_n} tp_pos={} prog_r={prog_r} sum={sum}", tp_n > 0)
        }
        "conn_large_utf16_serialize_session" => {
            let c1 = memory()?;
            c1.execute_batch("PRAGMA encoding = 'UTF-16le'; CREATE TABLE t(id INTEGER PRIMARY KEY, s TEXT, b BLOB);")?;
            let big = "a".repeat(250_000);
            c1.execute("INSERT INTO t VALUES (1, ?1, zeroblob(200000))", [&big])?;
            let got: String = c1.query_row("SELECT s FROM t WHERE id=1", [], |r| r.get(0))?;
            let blen: usize = c1.query_row("SELECT b FROM t WHERE id=1", [], |r| Ok(r.get::<_, Vec<u8>>(0)?.len()))?;

            let mut c_ser = memory()?;
            c_ser.execute_batch("CREATE TABLE u(id INTEGER PRIMARY KEY, v TEXT); INSERT INTO u VALUES (1, 'one');")?;
            let mut sess = Session::new(&c_ser)?;
            sess.attach(None::<&str>)?;
            c_ser.execute_batch("INSERT INTO u VALUES (2, 'two');")?;
            let cs1 = sess.changeset()?;
            c_ser.execute_batch("INSERT INTO u VALUES (3, 'three');")?;
            let mut sess2 = Session::new(&c_ser)?;
            sess2.attach(None::<&str>)?;
            c_ser.execute_batch("UPDATE u SET v = 'TWO' WHERE id = 2;")?;
            let cs2 = sess2.changeset()?;
            drop(sess2);
            drop(sess);
            let inv = cs1.invert()?;
            let cat = Changeset::concat(&cs1, &cs2)?;
            let mut cg = Changegroup::new()?;
            cg.add(&cs1)?;
            cg.add(&cs2)?;
            let grp = cg.output()?;

            let data = c_ser.serialize("main")?;
            let mut c_dst = memory()?;
            let sz = data.len();
            c_dst.deserialize_read_exact("main", Cursor::new(&*data), sz, false)?;
            c_dst.apply(&inv, None::<fn(&str) -> bool>, |ct, _| {
                if matches!(
                    ct,
                    ConflictType::SQLITE_CHANGESET_DATA | ConflictType::SQLITE_CHANGESET_CONFLICT
                ) {
                    ConflictAction::SQLITE_CHANGESET_ABORT
                } else {
                    ConflictAction::SQLITE_CHANGESET_OMIT
                }
            })?;
            let after_inv: i64 = int(&c_dst, "SELECT count(*) FROM u")?;
            format!(
                "u16={} blen={blen} inv={} cat={} grp={} after_inv={after_inv}",
                got.len(),
                has_changes(&inv)?,
                has_changes(&cat)?,
                has_changes(&grp)?
            )
        }
        "conn_25_connections_autocommit" => {
            let db = dir.join("many.db");
            let first = Connection::open(&db)?;
            first.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (0);")?;
            let mut conns = Vec::with_capacity(25);
            for _ in 0..25 {
                let c = Connection::open(&db)?;
                c.busy_timeout(Duration::from_millis(2000))?;
                conns.push(c);
            }
            for i in 1..=20 {
                conns[i % conns.len()].execute("INSERT INTO t VALUES (?1)", [i as i64])?;
            }
            let sum = count_sum(&conns[0]);
            let cmd_ok = std::process::Command::new("true")
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            format!("sum={sum} cmd={cmd_ok}")
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}
