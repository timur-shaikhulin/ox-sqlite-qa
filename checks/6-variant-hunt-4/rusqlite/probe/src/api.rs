//! Prepares, progress and collation callbacks, backups, closing.
use crate::util::*;
use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags, Result};
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};

/// About three thousand turns of a loop.
const LOOP: &str = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<3000)
                    SELECT sum(i) FROM n";

/// How often the callback below was called.
static NEEDED: AtomicI64 = AtomicI64::new(0);

fn needed_ignored(_: &Connection, _: &str) -> Result<()> {
    NEEDED.fetch_add(1, SeqCst);
    Ok(())
}

/// Registers the collation: the reverse of the binary order.
fn needed_registered(c: &Connection, name: &str) -> Result<()> {
    NEEDED.fetch_add(1, SeqCst);
    c.create_collation(name, |a: &str, b: &str| b.cmp(a))
}

/// The number of calls since the last time.
fn needed() -> i64 {
    NEEDED.swap(0, SeqCst)
}

fn text(c: &Connection, sql: &str) -> String {
    val(c.query_row(sql, [], |r| r.get::<_, String>(0)))
}

/// A source of several pages, some of them free, with settings of its own.
fn source(db: &str) -> Result<Connection> {
    let c = open(db)?;
    c.execute_batch(
        "PRAGMA page_size=1024; PRAGMA auto_vacuum=INCREMENTAL;
         CREATE TABLE t(id INTEGER PRIMARY KEY, x); CREATE INDEX i ON t(x);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<200)
         INSERT INTO t SELECT i, i || hex(zeroblob(50)) FROM n;
         DELETE FROM t WHERE id>150;
         PRAGMA user_version=7; PRAGMA application_id=9",
    )?;
    Ok(c)
}

/// The two files, compared: lengths, format bytes of the copy, and the number
/// of bytes that differ outside the header's counters (bytes 24 to 27 and
/// 92 to 99).
fn files(a: &str, b: &str) -> String {
    let (a, b) = match (std::fs::read(a), std::fs::read(b)) {
        (Ok(a), Ok(b)) => (a, b),
        _ => return "a file is missing".to_string(),
    };
    let counter = |i: usize| (24..28).contains(&i) || (92..100).contains(&i);
    let differ = a
        .iter()
        .zip(&b)
        .enumerate()
        .filter(|(i, (x, y))| x != y && !counter(*i))
        .count();
    format!(
        "lengths={},{} format={:?} differ={differ}",
        a.len(),
        b.len(),
        b.get(18..20)
    )
}

fn step(b: &Backup<'_, '_>, n: i32) -> String {
    let r = val(b.step(n));
    let p = b.progress();
    format!("{r}:{}/{}", p.remaining, p.pagecount)
}

/// The errors (or not) of preparing texts of more than one statement.
fn prepares(c: &Connection, texts: &[&str]) -> String {
    let mut out = Vec::new();
    for sql in texts {
        out.push(match c.prepare(sql) {
            Ok(_) => "ok".to_string(),
            Err(e) => e.to_string(),
        });
    }
    out.join(" | ")
}

fn progress_calls(c: &mut Connection, sizes: &[i32], sql: &str) -> Result<String> {
    let mut out = String::new();
    for n in sizes {
        let calls = counter();
        let calls1 = calls.clone();
        c.progress_handler(
            *n,
            Some(move || {
                add(&calls1);
                false
            }),
        )?;
        int(c, sql)?;
        out += &format!("{n}:{} ", get(&calls));
    }
    Ok(out)
}

fn backup(name: &str, db: &str) -> Result<Option<String>> {
    let other = format!("{db}2");
    Ok(Some(match name {
        "file_bytes" | "file_bytes_wal_source" | "file_bytes_over_larger_file" => {
            let from = source(db)?;
            if name.contains("wal") {
                from.execute_batch("PRAGMA journal_mode=WAL; INSERT INTO t VALUES(900,'n')")?;
            }
            let mut to = open(&other)?;
            to.execute_batch("PRAGMA page_size=1024")?;
            if name.contains("larger") {
                to.execute_batch("CREATE TABLE big(x); INSERT INTO big VALUES(zeroblob(900000))")?;
            }
            let r = {
                let b = Backup::new(&from, &mut to)?;
                val(b.run_to_completion(5, ms(0), None))
            };
            let check = text(&to, "PRAGMA integrity_check");
            let version = val(int(&to, "PRAGMA user_version"));
            let free = val(int(&to, "PRAGMA freelist_count"));
            let closed = (from.close().is_ok(), to.close().is_ok());
            format!(
                "{r} {check} version={version} free={free} closed={closed:?} {}",
                files(db, &other)
            )
        }
        "malformed_schema" => {
            {
                let c = source(db)?;
                c.execute_batch(
                    "PRAGMA writable_schema=ON;
                     UPDATE sqlite_schema SET sql='CREATE TABLE broken(' WHERE name='t'",
                )?;
            }
            let from = open(db)?;
            let direct = val(int(&from, "SELECT count(*) FROM t"));
            let mut to = open(&other)?;
            let r = {
                match Backup::new(&from, &mut to) {
                    Ok(b) => val(b.run_to_completion(5, ms(0), None)),
                    Err(e) => format!("new {}", err(&e)),
                }
            };
            let copy = val(int(&to, "SELECT count(*) FROM t"));
            drop((from, to));
            format!("read={direct} {r} copy={copy} {}", files(db, &other))
        }
        "malformed_schema_opened_before" => {
            let from = source(db)?;
            from.execute_batch(
                "PRAGMA writable_schema=ON;
                 UPDATE sqlite_schema SET sql='CREATE TABLE broken(' WHERE name='t'",
            )?;
            let mut to = open(&other)?;
            let r = match Backup::new(&from, &mut to) {
                Ok(b) => val(b.run_to_completion(1000, ms(0), None)),
                Err(e) => format!("new {}", err(&e)),
            };
            drop((from, to));
            format!("{r} {}", files(db, &other))
        }
        "source_interrupted" => {
            let from = source(db)?;
            let mut to = open(&other)?;
            let mut st = from.prepare("SELECT id FROM t")?;
            let mut rows = st.query([])?;
            rows.next()?;
            from.get_interrupt_handle().interrupt();
            let r = {
                let b = Backup::new(&from, &mut to)?;
                format!("{} {}", step(&b, 5), step(&b, -1))
            };
            let next = match rows.next() {
                Ok(r) => format!("row={}", r.is_some()),
                Err(e) => err(&e),
            };
            drop(rows);
            format!("{r} next={next} copy={}", count(&to))
        }
        "destination_interrupted" => {
            // (nothing runs there: the interrupt has nothing to stop)
            let from = source(db)?;
            let mut to = open(&other)?;
            let h = to.get_interrupt_handle();
            let r = {
                let b = Backup::new(&from, &mut to)?;
                let one = step(&b, 5);
                h.interrupt();
                format!("{one} {}", step(&b, -1))
            };
            format!("{r} copy={}", count(&to))
        }
        "source_in_write_transaction" => {
            let from = source(db)?;
            let mut to = open(&other)?;
            from.execute_batch("BEGIN; INSERT INTO t VALUES(900,'n')")?;
            let r = {
                let b = Backup::new(&from, &mut to)?;
                let one = step(&b, 5);
                from.execute_batch("COMMIT")?;
                let two = step(&b, 5);
                from.execute_batch("BEGIN; INSERT INTO t VALUES(901,'n')")?;
                let three = step(&b, 5);
                from.execute_batch("ROLLBACK")?;
                format!("{one} {two} {three} {}", step(&b, -1))
            };
            format!("{r} copy={}", count(&to))
        }
        "source_shrinks_between_steps" => {
            let from = source(db)?;
            let mut to = open(&other)?;
            let r = {
                let b = Backup::new(&from, &mut to)?;
                let one = step(&b, 20);
                let vacuum = val(from.execute_batch("DELETE FROM t WHERE id>5; VACUUM"));
                let two = step(&b, 1);
                format!("{one} vacuum={vacuum} {two} {}", step(&b, -1))
            };
            let check = text(&to, "PRAGMA integrity_check");
            format!("{r} copy={} {check}", count(&to))
        }
        "empty_source" => {
            let from = open(db)?;
            let mut to = create(&other)?;
            let r = {
                let b = Backup::new(&from, &mut to)?;
                format!("{} {}", step(&b, 1), step(&b, 1))
            };
            let n = val(int(&to, "SELECT count(*) FROM sqlite_schema"));
            let pages = val(int(&to, "PRAGMA page_count"));
            format!("{r} tables={n} pages={pages}")
        }
        "read_only_destination" => {
            let from = source(db)?;
            drop(create(&other)?);
            let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
            let mut to = match std::env::var("QA_VFS") {
                Ok(v) => Connection::open_with_flags_and_vfs(&other, flags, v.as_str())?,
                Err(_) => Connection::open_with_flags(&other, flags)?,
            };
            let r = match Backup::new(&from, &mut to) {
                Ok(b) => format!("{} {}", step(&b, 5), step(&b, -1)),
                Err(e) => format!("new {}", err(&e)),
            };
            format!("{r} kept={}", count(&to))
        }
        "destination_max_page_count" => {
            let from = source(db)?;
            let mut to = open(&other)?;
            to.execute_batch("PRAGMA page_size=1024; CREATE TABLE t(x); PRAGMA max_page_count=4")?;
            let r = {
                let b = Backup::new(&from, &mut to)?;
                format!("{} {}", step(&b, 5), step(&b, -1))
            };
            format!("{r} copy={}", count(&to))
        }
        _ => return Ok(None),
    }))
}

pub fn case(name: &str, db: &str) -> Result<Option<String>> {
    if let Some(name) = name.strip_prefix("backup_") {
        return backup(name, db);
    }
    Ok(Some(match name {
        // ---- the text after the first statement
        "prepare_tail_one_more" => prepares(
            &create(db)?,
            &[
                "SELECT 1; SELECT 2",
                "SELECT 1; SELECT * FROM missing",
                "SELECT 1; bad(",
                "SELECT 1; DROP TABLE missing",
            ],
        ),
        "prepare_tail_two_more" => prepares(
            &create(db)?,
            &[
                "SELECT 1; SELECT 2; SELECT 3",
                "SELECT 1; SELECT 2; bad(",
                "SELECT 1; SELECT 2; SELECT * FROM missing",
                "SELECT 1; SELECT * FROM missing; bad(",
            ],
        ),
        "prepare_tail_nothing_more" => prepares(
            &create(db)?,
            &[
                "",
                " ",
                ";",
                "-- c",
                "SELECT 1;",
                "SELECT 1;;",
                "SELECT 1; -- c",
                "SELECT 1; /* open",
                "SELECT 1; ; SELECT 2",
                "; SELECT 1",
                "-- c\n; SELECT 1; SELECT 2",
            ],
        ),
        // ---- progress handler, with and without an interrupt handle
        "progress_calls_with_interrupt_handle" => {
            let mut c = create(db)?;
            let _h = c.get_interrupt_handle();
            progress_calls(&mut c, &[1, 7, 100, 499, 500, 501, 999, 1001, 5000], LOOP)?
        }
        "progress_calls_handle_taken_later" => {
            let mut c = create(db)?;
            let calls = counter();
            let calls1 = calls.clone();
            c.progress_handler(
                1000,
                Some(move || {
                    add(&calls1);
                    false
                }),
            )?;
            int(&c, LOOP)?;
            let one = get(&calls);
            let _h = c.get_interrupt_handle();
            int(&c, LOOP)?;
            format!("before={one} after={}", get(&calls) - one)
        }
        "progress_limit_small_statements_with_handle"
        | "progress_limit_one_statement_with_handle" => {
            let mut c = create(db)?;
            let _h = c.get_interrupt_handle();
            c.progress_handler(1000, Some(|| true))?;
            let mut refused = Vec::new();
            if name.contains("one_statement") {
                let mut st = c.prepare("SELECT count(x) FROM t")?;
                for i in 0..400 {
                    if st.query_row([], |r| r.get::<_, i64>(0)).is_err() {
                        refused.push(i);
                    }
                }
            } else {
                for i in 0..400 {
                    if int(&c, "SELECT count(x) FROM t").is_err() {
                        refused.push(i);
                    }
                }
            }
            let long = val(int(&c, LOOP));
            format!(
                "refused={} first={:?} long={long}",
                refused.len(),
                refused.first()
            )
        }
        // ---- collations that are asked for
        "collation_never_registered" => {
            let c = create(db)?;
            c.collation_needed(needed_ignored)?;
            let mut out = String::new();
            for sql in [
                "SELECT x FROM t ORDER BY x COLLATE zz",
                "SELECT x FROM t WHERE x COLLATE zz > 'a' ORDER BY x COLLATE zz",
                "SELECT x COLLATE zz FROM t GROUP BY 1 ORDER BY 1",
                "SELECT x FROM t ORDER BY x COLLATE zz, id COLLATE yy",
                "CREATE INDEX i ON t(x COLLATE zz)",
            ] {
                let r = c.prepare(sql).map(|_| ()).map_err(|e| e.to_string());
                out += &format!("{r:?} calls={} ", needed());
            }
            out
        }
        "collation_registered_when_needed" => {
            let c = create(db)?;
            c.collation_needed(needed_registered)?;
            let mut out = String::new();
            for sql in [
                "SELECT x FROM t WHERE x COLLATE zz < 'b' ORDER BY x COLLATE zz",
                "SELECT max(x COLLATE zz) FROM t",
                "SELECT x FROM t ORDER BY x COLLATE yy, id COLLATE xx",
            ] {
                let r = text(&c, sql);
                out += &format!("{r} calls={} ", needed());
            }
            out
        }
        "collation_removed_then_needed_again" => {
            let c = create(db)?;
            c.collation_needed(needed_registered)?;
            let mut st = c.prepare("SELECT x FROM t ORDER BY x COLLATE zz")?;
            let one = val(st.query_row([], |r| r.get::<_, String>(0)));
            let calls = needed();
            let removed = val(c.remove_collation("zz"));
            let two = val(st.query_row([], |r| r.get::<_, String>(0)));
            format!("{one} calls={calls} {removed} {two} calls={}", needed())
        }
        "collation_needed_in_batch" => {
            let c = create(db)?;
            c.collation_needed(needed_registered)?;
            let r = val(c.execute_batch(
                "CREATE TABLE z(x); CREATE INDEX zi ON z(x COLLATE zz);
                 INSERT INTO z VALUES('b'),('a'),('c')",
            ));
            let calls = needed();
            let x = text(
                &c,
                "SELECT group_concat(x) FROM (SELECT x FROM z ORDER BY x COLLATE zz)",
            );
            format!("{r} calls={calls} {x} calls={}", needed())
        }
        "collation_needed_waiting" => {
            create(db)?;
            let a = open(db)?;
            a.execute_batch("BEGIN EXCLUSIVE")?;
            let mut c = open(db)?;
            c.collation_needed(needed_registered)?;
            let l = authorized(&mut c, false)?;
            let h = later(a, 200, "COMMIT");
            let r = text(&c, "SELECT x FROM t ORDER BY x COLLATE zz");
            joined(h)?;
            format!("{r} calls={} {}", needed(), take(&l))
        }
        // ---- closing
        "close_with_leaked_statement" => {
            let c = create(db)?;
            std::mem::forget(c.prepare("SELECT 1")?);
            match c.close() {
                Ok(()) => "closed".to_string(),
                Err((c, e)) => {
                    let s = format!("{} then rows={}", err(&e), count(&c));
                    std::mem::forget(c);
                    s
                }
            }
        }
        "close_in_transaction_beside_reader" => {
            let c = create(db)?;
            let a = reading(db)?;
            c.execute_batch("BEGIN; INSERT INTO t(x) VALUES('n')")?;
            let r = c.close().map_err(|(_, e)| err(&e));
            a.execute_batch("COMMIT")?;
            let next = val(open(db)?.execute("INSERT INTO t(x) VALUES('m')", []));
            format!("{r:?} next={next} rows={}", count(&a))
        }
        _ => return Ok(None),
    }))
}
