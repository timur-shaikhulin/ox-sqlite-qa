//! WAL files used by two or more instances of ox-rusqlite in one process:
//! `a` has the file as its main database, `m` has it attached to an in-memory
//! one. For the original they are connections like any others.
use crate::util::*;
use rusqlite::backup::Backup;
#[cfg(not(feature = "ox"))]
use rusqlite::hooks::Wal;
use rusqlite::wal::CheckpointMode;
// the replacement keeps this type in another module
#[cfg(feature = "ox")]
use rusqlite::wal::Wal;
use rusqlite::{Connection, Result};
use std::io::Read;
use std::sync::{Arc, Mutex};

const MODES: [(&str, CheckpointMode); 4] = [
    ("passive", CheckpointMode::PASSIVE),
    ("full", CheckpointMode::FULL),
    ("restart", CheckpointMode::RESTART),
    ("truncate", CheckpointMode::TRUNCATE),
];
const CHECK: &str = "PRAGMA integrity_check";

fn checkpoint(c: &Connection, mode: CheckpointMode) -> String {
    // (every database of the connection; the in-memory one has no log)
    let name = if int(
        c,
        "SELECT count(*) FROM pragma_database_list WHERE name='x'",
    )
    .unwrap_or(0)
        > 0
    {
        "x"
    } else {
        "main"
    };
    val(c.wal_checkpoint_v2(Some(name), mode))
}

/// The checkpoint modes in turn by `c`, each followed by the log's length.
fn all_modes(c: &Connection, log: &str) -> String {
    let mut out = Vec::new();
    for (name, mode) in MODES {
        out.push(format!("{name}={} log={}", checkpoint(c, mode), len(log)));
    }
    out.join(" ")
}

pub fn case(name: &str, db: &str) -> Result<Option<String>> {
    let log = format!("{db}-wal");
    let shm = format!("{db}-shm");
    let line = match name {
        "control_attached_sees_commits" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            let mut out = Vec::new();
            for _ in 0..3 {
                out.push(format!("{}{}", add_row(&a), count(&m)));
                out.push(format!("{}{}", add_row(&m), count(&a)));
            }
            format!("{} {}", out.join(" "), text(&m, "PRAGMA x.integrity_check"))
        }
        "busy_snapshot" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            let mut out = Vec::new();
            for (r, w) in [(&m, &a), (&a, &m)] {
                r.execute_batch("BEGIN; SELECT count(*) FROM t")?;
                out.push(add_row(w));
                out.push(count(r));
                out.push(add_row(r));
                out.push(batch(r, "ROLLBACK"));
                out.push(add_row(r));
                out.push(count(w));
            }
            out.join(" ")
        }
        "one_writer" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            let mut out = Vec::new();
            for (h, o) in [(&m, &a), (&a, &m)] {
                for begin in ["BEGIN IMMEDIATE", "BEGIN EXCLUSIVE"] {
                    h.execute_batch(begin)?;
                    out.push(add_row(h));
                    out.push(add_row(o));
                    out.push(batch(o, "BEGIN IMMEDIATE"));
                    out.push(count(o));
                    h.execute_batch("COMMIT")?;
                    out.push(count(o));
                    out.push(add_row(o));
                }
            }
            out.join(" ")
        }
        "checkpoint_modes_idle" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            let mut out = Vec::new();
            for (w, c) in [(&m, &a), (&a, &m)] {
                for (name, mode) in MODES {
                    add_row(w);
                    add_row(w);
                    let r = checkpoint(c, mode);
                    out.push(format!("{name}={r} log={} rows={}", len(&log), count(w)));
                }
            }
            out.join(" ")
        }
        "checkpoint_modes_with_reader" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            m.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            for _ in 0..5 {
                add_row(&a);
            }
            let one = all_modes(&a, &log);
            let old = count(&m);
            m.execute_batch("COMMIT")?;
            let new = count(&m);
            let two = all_modes(&a, &log);
            format!("{one} old={old} new={new} {two} {}", text(&a, CHECK))
        }
        // (the reader has the newest snapshot: everything can be copied, but
        // the log cannot start again)
        "checkpoint_modes_with_newest_reader" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            add_row(&a);
            m.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            let one = all_modes(&a, &log);
            let w = add_row(&a);
            let old = count(&m);
            m.execute_batch("COMMIT")?;
            format!(
                "{one} {w} old={old} new={} {}",
                count(&m),
                all_modes(&m, &log)
            )
        }
        "checkpoint_modes_with_writer" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            m.execute_batch("BEGIN IMMEDIATE; INSERT INTO t(x) VALUES('n')")?;
            let one = all_modes(&a, &log);
            let old = count(&a);
            let c = batch(&m, "COMMIT");
            format!(
                "{one} old={old} {c} new={} {}",
                count(&a),
                all_modes(&a, &log)
            )
        }
        "checkpoint_waits_for_reader" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            m.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            add_row(&a);
            a.busy_timeout(ms(10_000))?;
            let h = later(m, 200, "COMMIT");
            let r = checkpoint(&a, CheckpointMode::TRUNCATE);
            let m = joined(h)?;
            format!("{r} log={} rows={}", len(&log), count(&m))
        }
        // The log starts again with fewer frames than the other side knows.
        "restart_then_short_log" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            let mut out = Vec::new();
            for i in 0..12 {
                let (w, r) = if i % 2 == 0 { (&a, &m) } else { (&m, &a) };
                for _ in 0..30 {
                    w.execute("INSERT INTO t(x) VALUES('n')", [])?;
                }
                let n = count(r);
                let mode = MODES[i % 4].1;
                let c = checkpoint(if i % 3 == 0 { r } else { w }, mode);
                add_row(r);
                out.push(format!("{n} {c} {}", count(w)));
            }
            format!("{} {}", out.join(" "), text(&a, CHECK))
        }
        // More than two parts of the index (4062 and 4096 frames), written by
        // one instance, thrown away, and small commits after it.
        "growth_and_rollback" => {
            let a = create_wal(db)?;
            a.execute_batch("PRAGMA wal_autocheckpoint=0; PRAGMA cache_size=20")?;
            let m = attached(db)?;
            m.execute_batch(
                "PRAGMA wal_autocheckpoint=0; PRAGMA x.synchronous=OFF; PRAGMA x.cache_size=20",
            )?;
            m.execute_batch("BEGIN")?;
            many_rows(&m, 9000, 3900)?;
            let during = count(&a);
            m.execute_batch("ROLLBACK")?;
            let w = add_row(&a);
            let after = count(&m);
            many_rows(&m, 9000, 3900)?;
            let big = count(&a);
            let c = checkpoint(&a, CheckpointMode::RESTART);
            let w2 = add_row(&m);
            let small = count(&a);
            let c2 = checkpoint(&m, CheckpointMode::TRUNCATE);
            format!(
                "{during} {w} {after} {big} {c} {w2} {small} {c2} db={} {}",
                len(db),
                text(&a, CHECK)
            )
        }
        "spill_and_rollback" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            m.execute_batch("PRAGMA x.cache_size=5; PRAGMA x.synchronous=OFF")?;
            let mut out = Vec::new();
            for _ in 0..5 {
                m.execute_batch("BEGIN")?;
                many_rows(&m, 300, 3000)?;
                out.push(count(&a));
                m.execute_batch("ROLLBACK")?;
                out.push(add_row(&a));
                out.push(count(&m));
            }
            format!("{} {}", out.join(" "), text(&m, "PRAGMA x.integrity_check"))
        }
        "spill_and_savepoint" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            m.execute_batch("PRAGMA x.cache_size=5; PRAGMA x.synchronous=OFF; BEGIN")?;
            many_rows(&m, 200, 3000)?;
            m.execute_batch("SAVEPOINT s")?;
            many_rows(&m, 300, 3000)?;
            m.execute_batch("ROLLBACK TO s; INSERT INTO t(x) VALUES('n')")?;
            let old = count(&a);
            m.execute_batch("COMMIT")?;
            let new = count(&a);
            let w = add_row(&a);
            format!("{old} {new} {w} {} {}", count(&m), text(&a, CHECK))
        }
        // An old snapshot survives many commits and passive checkpoints.
        "old_snapshot_many_commits" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            let n = attached(db)?;
            m.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            for _ in 0..1500 {
                a.execute("INSERT INTO t(x) VALUES('n')", [])?;
            }
            n.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            for _ in 0..1500 {
                a.execute("INSERT INTO t(x) VALUES('n')", [])?;
            }
            let olds = format!("{} {}", count(&m), count(&n));
            let one = len(&log);
            m.execute_batch("COMMIT")?;
            let next = format!("{} {}", count(&m), count(&n));
            n.execute_batch("COMMIT")?;
            add_row(&a);
            add_row(&a);
            format!(
                "{olds} log={one} {next} {} log={} db={}",
                count(&n),
                len(&log),
                len(db)
            )
        }
        // A query in progress goes on in its snapshot.
        "open_query_and_checkpoint" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            let seen = {
                let mut s = m.prepare("SELECT id FROM t ORDER BY id")?;
                let mut rows = s.query([])?;
                let mut v: Vec<i64> = Vec::new();
                while let Some(r) = rows.next()? {
                    v.push(r.get(0)?);
                    a.execute("INSERT INTO t(x) VALUES('n')", [])?;
                    a.wal_checkpoint_v2(Some("main"), CheckpointMode::PASSIVE)?;
                }
                format!("{v:?}")
            };
            format!("{seen} {}", count(&m))
        }
        "leave_wal_refused" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            let mode = "PRAGMA journal_mode=DELETE";
            let mut out = vec![add_row(&m), count(&a), text(&a, mode)];
            out.push(add_row(&m));
            m.execute_batch("DETACH x")?;
            out.push(count(&a));
            out.push(text(&a, mode));
            out.push(format!("log={} shm={}", exists(&log), exists(&shm)));
            attach(&m, db, "x")?;
            out.push(add_row(&m));
            out.push(count(&a));
            out.push(text(&m, "PRAGMA x.journal_mode"));
            out.join(" ")
        }
        "enter_wal_seen" => {
            let a = create(db)?;
            let m = attached(db)?;
            let mut out = vec![count(&m), text(&a, "PRAGMA journal_mode=WAL")];
            out.push(add_row(&a));
            out.push(count(&m));
            out.push(text(&m, "PRAGMA x.journal_mode"));
            out.push(add_row(&m));
            out.push(count(&a));
            out.push(format!("log={}", exists(&log)));
            out.join(" ")
        }
        "last_close_log" => {
            let mut out = Vec::new();
            for attached_first in [true, false] {
                let a = if attached_first {
                    create_wal(db)?
                } else {
                    open(db)?
                };
                let m = attached(db)?;
                add_row(&a);
                add_row(&m);
                let (one, two) = if attached_first { (m, a) } else { (a, m) };
                drop(one);
                out.push(format!("log={}", exists(&log)));
                out.push(add_row(&two));
                out.push(count(&two));
                drop(two);
                out.push(format!("log={} db={}", exists(&log), len(db)));
            }
            out.push(count(&open(db)?));
            out.join(" ")
        }
        "last_close_shm" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            add_row(&m);
            let one = len(&shm);
            drop(a);
            let two = len(&shm);
            drop(m);
            format!("open={one} one_closed={two} all_closed={}", len(&shm))
        }
        "file_made_again" => {
            let mut out = Vec::new();
            for i in 1..=4 {
                let a = create_wal(db)?;
                let m = attached(db)?;
                for _ in 0..i {
                    add_row(&m);
                }
                out.push(count(&a));
                out.push(checkpoint(&a, CheckpointMode::PASSIVE));
                drop(m);
                drop(a);
                for f in [db, log.as_str(), shm.as_str()] {
                    let _ = std::fs::remove_file(f);
                }
            }
            out.join(" ")
        }
        "dropped_in_transaction" => {
            let a = create_wal(db)?;
            let mut out = Vec::new();
            for _ in 0..3 {
                let m = attached(db)?;
                m.execute_batch("PRAGMA x.cache_size=5; BEGIN IMMEDIATE")?;
                many_rows(&m, 100, 3000)?;
                out.push(add_row(&a));
                drop(m);
                out.push(add_row(&a));
                out.push(count(&a));
            }
            format!("{} {}", out.join(" "), text(&a, CHECK))
        }
        "exclusive_locking_mode" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            let mut out = vec![add_row(&m)];
            out.push(text(&a, "PRAGMA locking_mode=EXCLUSIVE"));
            out.push(add_row(&a));
            out.push(count(&m));
            out.push(add_row(&m));
            out.push(text(&a, "PRAGMA locking_mode=NORMAL"));
            out.push(count(&a));
            out.push(count(&m));
            out.push(add_row(&m));
            out.push(count(&a));
            out.join(" ")
        }
        "schema_changes_seen" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            let mut out = Vec::new();
            let one = int(&m, "PRAGMA x.data_version")?;
            out.push(batch(&a, "ALTER TABLE t ADD COLUMN y DEFAULT 7"));
            out.push(val(int(&m, "SELECT sum(y) FROM t")));
            let two = int(&m, "PRAGMA x.data_version")?;
            out.push(format!("changed={}", one != two));
            out.push(batch(
                &m,
                "CREATE INDEX x.i ON t(y); PRAGMA x.user_version=42",
            ));
            out.push(val(int(&a, "PRAGMA user_version")));
            out.push(val(int(&a, "PRAGMA schema_version")));
            out.push(val(int(
                &a,
                "SELECT count(*) FROM t INDEXED BY i WHERE y=7",
            )));
            out.push(format!(
                "own_changed={}",
                int(&m, "PRAGMA x.data_version")? != two
            ));
            out.push(batch(&a, "DROP INDEX i"));
            out.push(val(int(
                &m,
                "SELECT count(*) FROM t INDEXED BY i WHERE y=7",
            )));
            out.join(" ")
        }
        "vacuum" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            many_rows(&a, 500, 3000)?;
            let mut out = vec![count(&m)];
            a.execute_batch("DELETE FROM t WHERE id>10")?;
            out.push(count(&m));
            out.push(batch(&a, "VACUUM"));
            out.push(count(&m));
            out.push(val(int(&m, "PRAGMA x.page_count")));
            many_rows(&m, 100, 3000)?;
            m.execute_batch("DELETE FROM t WHERE id>20")?;
            out.push(batch(&m, "VACUUM x"));
            out.push(count(&a));
            out.push(val(int(&a, "PRAGMA page_count")));
            out.push(checkpoint(&a, CheckpointMode::TRUNCATE));
            out.push(format!(
                "db={} {}",
                len(db),
                text(&m, "PRAGMA x.integrity_check")
            ));
            out.join(" ")
        }
        "backup_into_the_file" => {
            let a = create_wal(db)?;
            let mut m = attached(db)?;
            let s = open(":memory:")?;
            s.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x)")?;
            many_rows(&s, 200, 2000)?;
            let mut out = vec![count(&a)];
            {
                let b = Backup::new_with_names(&s, "main", &mut m, "x")?;
                out.push(val(b.run_to_completion(50, ms(1), None)));
            }
            out.push(count(&a));
            out.push(add_row(&a));
            out.push(count(&m));
            out.push(text(&a, "PRAGMA journal_mode"));
            out.push(text(&a, CHECK));
            out.join(" ")
        }
        "blob_and_foreign_update" => {
            let a = create_wal(db)?;
            let m = attached(db)?;
            let mut old = [0u8; 1];
            let mut out = Vec::new();
            {
                let mut b = a.blob_open("main", "t", "x", 1, true)?;
                out.push(val(m.execute("UPDATE t SET x='z' WHERE id=1", [])));
                let r = b.read_exact(&mut old).is_ok();
                out.push(format!("{r} {old:?}"));
            }
            out.push(text(&a, "SELECT x FROM t WHERE id=1"));
            {
                let _b = a.blob_open("main", "t", "x", 1, false)?;
                out.push(val(m.execute("UPDATE t SET x='y' WHERE id=1", [])));
            }
            out.push(val(m.execute("UPDATE t SET x='y' WHERE id=1", [])));
            out.push(text(&a, "SELECT x FROM t WHERE id=1"));
            out.join(" ")
        }
        "wal_hook_pages" => {
            let mut a = create_wal(db)?;
            let m = attached(db)?;
            let pages: Arc<Mutex<Vec<i32>>> = Arc::new(Mutex::new(Vec::new()));
            let p = pages.clone();
            a.wal_hook(Some(move |_: &mut Wal, n: i32| -> Result<()> {
                p.lock().unwrap().push(n);
                Ok(())
            }))?;
            for _ in 0..4 {
                add_row(&a);
                add_row(&m);
                add_row(&m);
            }
            checkpoint(&m, CheckpointMode::RESTART);
            add_row(&a);
            let v = pages.lock().unwrap().clone();
            format!("{v:?} rows={}", count(&a))
        }
        "busy_handler_calls" => {
            let a = create_wal(db)?;
            let mut m = attached(db)?;
            let calls = counter();
            let n = calls.clone();
            m.busy_handler(Some(move |i: i32| {
                add(&n);
                i < 5
            }))?;
            a.execute_batch("BEGIN IMMEDIATE")?;
            let one = add_row(&m);
            let first = get(&calls);
            a.execute_batch("COMMIT; BEGIN; SELECT count(*) FROM t")?;
            let two = add_row(&m);
            let second = get(&calls);
            let three = checkpoint(&m, CheckpointMode::TRUNCATE);
            format!("{one} {first} {two} {second} {three} {}", get(&calls))
        }
        // Each file is main in one instance and attached in the other.
        "crossed_files_wal" | "crossed_files_journal" => {
            let two = format!("{db}.two");
            let make = if name.ends_with("wal") {
                create_wal
            } else {
                create
            };
            let a = make(db)?;
            let b = make(&two)?;
            attach(&a, &two, "o")?;
            attach(&b, db, "o")?;
            let both = "BEGIN; UPDATE main.t SET x=x||'m'; UPDATE o.t SET x=x||'o'; COMMIT";
            let mut out = Vec::new();
            for i in 0..6 {
                out.push(batch(if i % 2 == 0 { &a } else { &b }, both));
            }
            let all =
                "SELECT (SELECT x FROM main.t WHERE id=1)||' '||(SELECT x FROM o.t WHERE id=1)";
            out.push(text(&a, all));
            out.push(text(&b, all));
            a.execute_batch("BEGIN IMMEDIATE")?;
            out.push(batch(&b, "BEGIN IMMEDIATE"));
            out.push(batch(&a, "ROLLBACK"));
            out.push(batch(&b, "BEGIN IMMEDIATE; ROLLBACK"));
            out.push(text(&a, CHECK));
            out.push(text(&b, CHECK));
            out.join(" ")
        }
        "hard_link_journal" => {
            let a = create(db)?;
            let link = format!("{db}.link");
            std::fs::hard_link(db, &link).expect("hard link");
            let b = open(&link)?;
            b.busy_timeout(ms(0))?;
            let mut out = Vec::new();
            for _ in 0..3 {
                out.push(add_row(&a));
                out.push(count(&b));
                out.push(add_row(&b));
                out.push(count(&a));
            }
            a.execute_batch("BEGIN IMMEDIATE")?;
            out.push(add_row(&b));
            out.push(count(&b));
            out.push(batch(&a, "COMMIT"));
            out.push(text(&b, CHECK));
            out.join(" ")
        }
        "symbolic_link_wal" => {
            let a = create_wal(db)?;
            let link = format!("{db}.sym");
            std::os::unix::fs::symlink(db, &link).expect("symbolic link");
            let m = attached(&link)?;
            let b = open(&link)?;
            let mut out = Vec::new();
            for c in [&a, &m, &b] {
                out.push(add_row(c));
                out.push(format!("{}{}{}", count(&a), count(&m), count(&b)));
            }
            out.push(checkpoint(&m, CheckpointMode::TRUNCATE));
            out.push(format!("log={}", len(&log)));
            out.join(" ")
        }
        "read_only_attached" => {
            let a = create_wal(db)?;
            let m = open(":memory:")?;
            m.busy_timeout(ms(0))?;
            attach(&m, &format!("file:{db}?mode=ro"), "x")?;
            let mut out = Vec::new();
            for _ in 0..3 {
                add_row(&a);
                out.push(count(&m));
                a.wal_checkpoint_v2(Some("main"), CheckpointMode::RESTART)?;
                out.push(count(&m));
            }
            out.push(add_row(&m));
            drop(a);
            out.push(count(&m));
            out.join(" ")
        }
        "three_instances" => {
            let two = format!("{db}.two");
            let a = create_wal(db)?;
            let m = attached(db)?;
            let o = create(&two)?;
            o.execute_batch("DROP TABLE t")?;
            attach(&o, db, "x")?;
            let all = [&a, &m, &o];
            let mut wrong = 0;
            for i in 0..90i64 {
                all[(i % 3) as usize].execute("INSERT INTO t(x) VALUES('n')", [])?;
                for c in all {
                    if int(c, "SELECT count(*) FROM t")? != 4 + i {
                        wrong += 1;
                    }
                }
                if i % 20 == 19 {
                    let c = all[(i % 7 % 3) as usize];
                    checkpoint(c, MODES[(i / 20 % 4) as usize].1);
                }
            }
            format!("wrong={wrong} {}", text(&a, CHECK))
        }
        // A copy of the files, as a crash leaves them: the first to come
        // recovers the log, in either instance.
        "recovery_by_attached" | "recovery_with_garbage_index" => {
            let a = create_wal(db)?;
            for _ in 0..50 {
                add_row(&a);
            }
            let c = format!("{db}.copy");
            std::fs::copy(db, &c).expect("copy");
            std::fs::copy(&log, format!("{c}-wal")).expect("copy");
            if name.ends_with("index") {
                std::fs::write(format!("{c}-shm"), vec![0xA5u8; 65536]).expect("write");
            }
            let m = attached(&c)?;
            let one = count(&m);
            let b = open(&c)?;
            b.busy_timeout(ms(0))?;
            let two = count(&b);
            let w = add_row(&b);
            format!("{one} {two} {w} {} {}", count(&m), text(&b, CHECK))
        }
        // The last frames of the log are not whole: they do not count.
        "recovery_of_a_torn_log" => {
            let a = create_wal(db)?;
            for _ in 0..50 {
                add_row(&a);
            }
            let c = format!("{db}.copy");
            std::fs::copy(db, &c).expect("copy");
            let mut bytes = std::fs::read(&log).expect("read");
            bytes.truncate(bytes.len() - 100);
            std::fs::write(format!("{c}-wal"), &bytes).expect("write");
            let b = open(&c)?;
            b.busy_timeout(ms(0))?;
            let m = attached(&c)?;
            let one = format!("{} {}", count(&m), count(&b));
            let w = add_row(&m);
            format!("{one} {w} {} log={}", count(&b), len(&format!("{c}-wal")))
        }
        "page_sizes" => {
            let mut out = Vec::new();
            for size in [512, 65536] {
                let f = format!("{db}.{size}");
                let a = open(&f)?;
                a.busy_timeout(ms(0))?;
                a.execute_batch(&format!(
                    "PRAGMA page_size={size}; PRAGMA journal_mode=WAL; PRAGMA synchronous=OFF; \
                     CREATE TABLE t(id INTEGER PRIMARY KEY, x)"
                ))?;
                let m = attached(&f)?;
                m.execute_batch("PRAGMA x.synchronous=OFF")?;
                many_rows(&m, 40, 5000)?;
                out.push(count(&a));
                many_rows(&a, 40, 5000)?;
                out.push(count(&m));
                out.push(checkpoint(&m, CheckpointMode::RESTART));
                out.push(add_row(&a));
                out.push(count(&m));
                out.push(text(&m, "PRAGMA x.integrity_check"));
            }
            out.join(" ")
        }
        // Renaming a file that is open is not a thing SQLite promises to
        // survive; but the old connection has the old files to itself here.
        "old_connection_after_rename" => {
            let a = create_wal(db)?;
            add_row(&a);
            let old = format!("{db}.old");
            for end in ["", "-wal", "-shm"] {
                let _ = std::fs::rename(format!("{db}{end}"), format!("{old}{end}"));
            }
            let b = create_wal(db)?;
            let new = add_row(&b);
            let one = add_row(&a);
            let rows = format!("{} {}", count(&a), count(&b));
            drop(b);
            let two = add_row(&a);
            format!("{new} {one} {rows} {two} {}", count(&a))
        }
        _ => return Ok(None),
    };
    Ok(Some(line))
}
