//! OS-level behaviour of the rusqlite API: locks between connections of one
//! process, read-only connections, backup, paths. One case per process:
//! `os-probe CASE DIR` prints one line.
use rusqlite::backup::{Backup, Progress};
use rusqlite::{Connection, OpenFlags, Result};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// The codes only. `sqlite_error` also covers ox-rusqlite's `SqlInputError`,
/// which rusqlite without `modern_sqlite` reports as `SqliteFailure`.
fn err(e: &rusqlite::Error) -> String {
    match e.sqlite_error() {
        Some(f) => format!("err({:?},{})", f.code, f.extended_code),
        None => format!("err({e})"),
    }
}

fn res<T>(r: Result<T>) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(e) => err(&e),
    }
}

fn val<T: std::fmt::Display>(r: Result<T>) -> String {
    match r {
        Ok(v) => v.to_string(),
        Err(e) => err(&e),
    }
}

fn int(c: &Connection, sql: &str) -> String {
    val(c.query_row(sql, [], |r| r.get::<_, i64>(0)))
}

fn text(c: &Connection, sql: &str) -> String {
    val(c.query_row(sql, [], |r| r.get::<_, String>(0)))
}

fn read_only(p: &Path) -> Result<Connection> {
    Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

fn small_db(p: &Path) -> Result<()> {
    let c = Connection::open(p)?;
    c.execute_batch("CREATE TABLE t(a INTEGER, b BLOB); INSERT INTO t VALUES (1, x'0102'), (2, x'0304');")
}

fn wal_db(p: &Path) -> Result<()> {
    let c = Connection::open(p)?;
    c.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0))?;
    c.execute_batch("CREATE TABLE t(a INTEGER); INSERT INTO t VALUES (1), (2);")
}

/// The same program, in another process, inserts into DIR/a.db.
fn child_insert(dir: &Path) -> String {
    let exe = std::env::current_exe().expect("current_exe");
    match std::process::Command::new(exe).arg("child_insert").arg(dir).output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Err(e) => format!("spawn: {e}"),
    }
}

fn wait_ms(n: u64) {
    thread::sleep(Duration::from_millis(n));
}

/// B writes while A holds the write lock and commits 400 ms later.
fn contended_insert(dir: &Path, setup: fn(&Connection) -> Result<()>) -> Result<String> {
    let p = dir.join("busy.db");
    let a = Connection::open(&p)?;
    a.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0))?;
    a.execute_batch("CREATE TABLE t(x); BEGIN IMMEDIATE; INSERT INTO t VALUES (1);")?;
    let (tx, rx) = mpsc::channel();
    let p2 = p.clone();
    let h = thread::spawn(move || -> String {
        let r = (|| -> Result<usize> {
            let b = Connection::open(&p2)?;
            setup(&b)?;
            tx.send(()).ok();
            b.execute("INSERT INTO t VALUES (2)", [])
        })();
        res(r)
    });
    rx.recv_timeout(Duration::from_secs(20)).ok();
    wait_ms(400);
    let commit = res(a.execute_batch("COMMIT"));
    let b = h.join().unwrap_or_else(|_| "panic".to_string());
    Ok(format!("b={b} a_commit={commit} rows={}", int(&a, "SELECT count(*) FROM t")))
}

fn run(case: &str, dir: &Path) -> Result<String> {
    let db: PathBuf = dir.join("a.db");
    Ok(match case {
        "version" => rusqlite::version().to_string(),

        // ---- busy timeout
        "busy_timeout_default" => int(&Connection::open(&db)?, "PRAGMA busy_timeout"),
        "busy_api_timeout_contended" => contended_insert(dir, |b| b.busy_timeout(Duration::from_millis(3000)))?,
        "busy_pragma_timeout_contended" => contended_insert(dir, |b| b.execute_batch("PRAGMA busy_timeout = 3000"))?,
        "busy_api_after_pragma_contended" => contended_insert(dir, |b| {
            b.execute_batch("PRAGMA busy_timeout = 1")?;
            b.busy_timeout(Duration::from_millis(3000))
        })?,
        "busy_wal_checkpoint_waits_for_reader" => {
            let a = Connection::open(&db)?;
            a.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0))?;
            a.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);")?;
            let (tx, rx) = mpsc::channel();
            let p2 = db.clone();
            let h = thread::spawn(move || -> String {
                let r = (|| -> Result<()> {
                    let b = Connection::open(&p2)?;
                    b.execute_batch("BEGIN")?;
                    b.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
                    tx.send(()).ok();
                    wait_ms(500);
                    b.execute_batch("COMMIT")
                })();
                res(r)
            });
            rx.recv_timeout(Duration::from_secs(20)).ok();
            a.execute_batch("INSERT INTO t VALUES (2)")?;
            let busy = int(&a, "PRAGMA wal_checkpoint(TRUNCATE)");
            let reader = h.join().unwrap_or_else(|_| "panic".to_string());
            format!("checkpoint_busy={busy} reader={reader}")
        }
        "busy_blob_open_waits" => {
            small_db(&db)?;
            let b = Connection::open(&db)?;
            b.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
            let a = Connection::open(&db)?;
            a.execute_batch("BEGIN EXCLUSIVE")?;
            let h = thread::spawn(move || -> String { res(b.blob_open("main", "t", "b", 1, true).map(|_| ())) });
            wait_ms(400);
            a.execute_batch("COMMIT")?;
            format!("blob_open={}", h.join().unwrap_or_else(|_| "panic".to_string()))
        }
        "busy_backup_destination_locked" => {
            let dst = dir.join("dst.db");
            small_db(&dst)?;
            let holder = Connection::open(&dst)?;
            holder.execute_batch("BEGIN EXCLUSIVE")?;
            let src = Connection::open_in_memory()?;
            src.execute_batch("CREATE TABLE s(x); INSERT INTO s VALUES (1)")?;
            let d2 = dst.clone();
            let h = thread::spawn(move || -> String { res(src.backup("main", &d2, None::<fn(Progress)>)) });
            wait_ms(400);
            holder.execute_batch("COMMIT")?;
            let r = h.join().unwrap_or_else(|_| "panic".to_string());
            format!("backup={r} dst={}", text(&holder, "SELECT group_concat(name) FROM sqlite_schema"))
        }
        "busy_backup_source_locked" => {
            small_db(&db)?;
            let src = Connection::open(&db)?;
            src.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
            let holder = Connection::open(&db)?;
            holder.execute_batch("BEGIN EXCLUSIVE")?;
            let dst = dir.join("dst.db");
            let d2 = dst.clone();
            let h = thread::spawn(move || -> String { res(src.backup("main", &d2, None::<fn(Progress)>)) });
            wait_ms(400);
            holder.execute_batch("COMMIT")?;
            let r = h.join().unwrap_or_else(|_| "panic".to_string());
            // (a backup that says ok must have copied the rows)
            let rows = if r == "ok" { int(&Connection::open(&dst)?, "SELECT count(*) FROM t") } else { "-".to_string() };
            format!("backup={r} dst_rows={rows}")
        }

        // ---- backup
        "backup_source_in_write_transaction" => {
            small_db(&db)?;
            let src = Connection::open(&db)?;
            src.execute_batch("BEGIN; INSERT INTO t VALUES (99, NULL);")?;
            let dst = dir.join("dst.db");
            let r = res(src.backup("main", &dst, None::<fn(Progress)>));
            src.execute_batch("ROLLBACK")?;
            let d = Connection::open(&dst)?;
            let tables = int(&d, "SELECT count(*) FROM sqlite_schema");
            let rows = if tables == "1" { int(&d, "SELECT count(*) FROM t") } else { "-".to_string() };
            format!("backup={r} dst_tables={tables} dst_rows={rows}")
        }
        "backup_of_wal_database_journal_mode" => {
            let src = Connection::open(&db)?;
            src.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0))?;
            src.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1)")?;
            let dst = dir.join("dst.db");
            let r = res(src.backup("main", &dst, None::<fn(Progress)>));
            let d = Connection::open(&dst)?;
            format!("backup={r} dst_journal_mode={}", text(&d, "PRAGMA journal_mode"))
        }

        // ---- read-only connections
        "ro_query_only_value" => {
            small_db(&db)?;
            int(&read_only(&db)?, "PRAGMA query_only")
        }
        "ro_create_temp_table" => {
            small_db(&db)?;
            let c = read_only(&db)?;
            let r = res(c.execute_batch("CREATE TEMP TABLE tt(x); INSERT INTO tt SELECT a FROM t;"));
            format!("{r} rows={}", int(&c, "SELECT count(*) FROM tt"))
        }
        // (a control: C opens what a read-only connection attaches, ':memory:'
        // included, read-only, so both are expected to refuse this)
        "ro_attach_memory_and_write" => {
            small_db(&db)?;
            let c = read_only(&db)?;
            let r = res(c.execute_batch("ATTACH ':memory:' AS m; CREATE TABLE m.x(a); INSERT INTO m.x SELECT a FROM t;"));
            format!("{r} rows={}", int(&c, "SELECT count(*) FROM m.x"))
        }
        "ro_vacuum_into" => {
            small_db(&db)?;
            let c = read_only(&db)?;
            let copy = dir.join("copy.db");
            let r = res(c.execute("VACUUM INTO ?1", [copy.to_str().unwrap()]));
            let rows = if r == "ok" { int(&Connection::open(&copy)?, "SELECT count(*) FROM t") } else { "-".to_string() };
            format!("{r} copy_rows={rows}")
        }
        "ro_journal_mode_wal" => {
            small_db(&db)?;
            let c = read_only(&db)?;
            let r = text(&c, "PRAGMA journal_mode = WAL");
            drop(c);
            let bytes = std::fs::read(&db).expect("read db");
            format!("{r} header_write_version={}", bytes[18])
        }
        "ro_backup_into_read_only" => {
            small_db(&db)?;
            let src = Connection::open_in_memory()?;
            src.execute_batch("CREATE TABLE other(y)")?;
            let mut ro = read_only(&db)?;
            let r = match Backup::new(&src, &mut ro) {
                Ok(b) => match b.step(-1) {
                    Ok(s) => format!("{s:?}"),
                    Err(e) => err(&e),
                },
                Err(e) => err(&e),
            };
            drop(ro);
            let c = Connection::open(&db)?;
            format!("{r} tables_after={}", text(&c, "SELECT group_concat(name) FROM sqlite_schema"))
        }
        "ro_hot_journal" => {
            let src_dir = dir.join("live");
            let crash_dir = dir.join("crashed");
            std::fs::create_dir_all(&src_dir).expect("mkdir");
            std::fs::create_dir_all(&crash_dir).expect("mkdir");
            let live = src_dir.join("h.db");
            let w = Connection::open(&live)?;
            w.execute_batch(
                "PRAGMA page_size = 1024; CREATE TABLE t(b);
                 WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 500)
                 INSERT INTO t SELECT CAST(printf('%0500d', n) AS BLOB) FROM c;
                 PRAGMA cache_size = 10; BEGIN; UPDATE t SET b = zeroblob(500);",
            )?;
            let crashed = crash_dir.join("h.db");
            std::fs::copy(&live, &crashed).expect("copy db");
            std::fs::copy(src_dir.join("h.db-journal"), crash_dir.join("h.db-journal")).expect("copy journal");
            drop(w);
            let r = match read_only(&crashed) {
                Ok(c) => int(&c, "SELECT count(*) FROM t WHERE b = zeroblob(500)"),
                Err(e) => err(&e),
            };
            format!("zeroed_rows={r} journal_left={}", crash_dir.join("h.db-journal").exists())
        }

        // ---- read-only access to a WAL database
        "ro_wal_open_flag" => {
            wal_db(&db)?;
            int(&read_only(&db)?, "SELECT count(*) FROM t")
        }
        "ro_wal_uri_mode_ro" => {
            wal_db(&db)?;
            let c = Connection::open(format!("file:{}?mode=ro", db.display()))?;
            int(&c, "SELECT count(*) FROM t")
        }
        "wal_database_without_write_permission" => {
            wal_db(&db)?;
            std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o444)).expect("chmod");
            let c = Connection::open(&db)?;
            int(&c, "SELECT count(*) FROM t")
        }

        // ---- a second process
        "second_process_while_open" => {
            small_db(&db)?;
            let a = Connection::open(&db)?;
            a.execute_batch("INSERT INTO t VALUES (3, NULL)")?;
            format!("child={}", child_insert(dir))
        }
        "second_process_after_uri_read_only_connection" => {
            small_db(&db)?;
            let a = Connection::open(&db)?;
            a.execute_batch("INSERT INTO t VALUES (3, NULL)")?;
            let b = Connection::open(format!("file:{}?mode=ro", db.display()))?;
            b.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
            drop(b);
            format!("child={}", child_insert(dir))
        }
        "child_insert" => {
            let c = Connection::open(&db)?;
            c.busy_timeout(Duration::ZERO)?;
            res(c.execute("INSERT INTO t VALUES (4, NULL)", []))
        }

        // ---- more than one connection of one process
        "attach_file_open_in_another_connection" => {
            small_db(&db)?;
            let a = Connection::open(&db)?;
            a.execute_batch("INSERT INTO t VALUES (3, NULL)")?;
            let b = Connection::open(dir.join("b.db"))?;
            b.busy_timeout(Duration::from_millis(1000))?;
            let r = res(b.execute("ATTACH ?1 AS x", [db.to_str().unwrap()]));
            format!("attach={r} rows={}", int(&b, "SELECT count(*) FROM x.t"))
        }
        "open_file_attached_by_another_connection" => {
            small_db(&db)?;
            let b = Connection::open(dir.join("b.db"))?;
            b.execute("ATTACH ?1 AS x", [db.to_str().unwrap()])?;
            b.query_row("SELECT count(*) FROM x.t", [], |r| r.get::<_, i64>(0))?;
            let a = Connection::open(&db)?;
            a.busy_timeout(Duration::from_millis(1000))?;
            let r = res(a.execute("INSERT INTO t VALUES (3, NULL)", []));
            format!("insert={r} rows={}", int(&a, "SELECT count(*) FROM t"))
        }
        "shared_memdb_vfs" => {
            let a = Connection::open("file:/os_shared_memdb?vfs=memdb")?;
            a.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (7)")?;
            let b = Connection::open("file:/os_shared_memdb?vfs=memdb")?;
            int(&b, "SELECT x FROM t")
        }
        "shared_cache_by_open_flag" => {
            let f = OpenFlags::default() | OpenFlags::SQLITE_OPEN_SHARED_CACHE;
            let a = Connection::open_with_flags("file:os_flag_mem?mode=memory", f)?;
            a.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (7)")?;
            let b = Connection::open_with_flags("file:os_flag_mem?mode=memory", f)?;
            int(&b, "SELECT x FROM t")
        }
        "shared_cache_uri_parameter_order" => {
            let a = Connection::open("file:os_order?mode=memory&cache=shared")?;
            a.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (7)")?;
            let b = Connection::open("file:os_order?cache=shared&mode=memory")?;
            int(&b, "SELECT x FROM t")
        }

        // ---- paths and modes
        "path_of_non_utf8_name" => {
            let p = dir.join(std::ffi::OsStr::from_bytes(b"n\xff.db"));
            let c = Connection::open(&p)?;
            c.execute_batch("CREATE TABLE t(x)")?;
            match c.path() {
                None => "path=None".to_string(),
                Some(s) => format!("path=Some(exists={})", Path::new(s).exists()),
            }
        }
        "journal_and_wal_mode_of_a_0600_database" => {
            small_db(&db)?;
            std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o600)).expect("chmod");
            let mode = |name: &str| match std::fs::metadata(dir.join(name)) {
                Ok(m) => format!("{:o}", m.permissions().mode() & 0o7777),
                Err(_) => "none".to_string(),
            };
            let c = Connection::open(&db)?;
            c.execute_batch("BEGIN; INSERT INTO t VALUES (3, NULL)")?;
            let j = mode("a.db-journal");
            c.execute_batch("COMMIT")?;
            c.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0))?;
            c.execute_batch("INSERT INTO t VALUES (4, NULL)")?;
            format!("journal={j} wal={} shm={}", mode("a.db-wal"), mode("a.db-shm"))
        }
        other => format!("unknown case {other}"),
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let line = match run(&args[1], Path::new(&args[2])) {
        Ok(s) => s,
        Err(e) => format!("setup {}: {e}", err(&e)),
    };
    println!("{}", line.replace(['\t', '\n'], " "));
}
