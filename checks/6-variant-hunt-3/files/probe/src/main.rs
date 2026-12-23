//! Files, locks and the time zone through rusqlite's API. One case per
//! process: `files-probe CASE DIR` prints one line. The original opens its
//! files with the VFS named in QA_VFS (see part.sh), ox-rusqlite with its
//! default; the cases `vfs_*` name the same VFS on both.
//! Exit 3: a step that is not the one under test failed.
use rusqlite::types::Value;
use rusqlite::{Connection, Error, OpenFlags, Result};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;
use std::time::Duration;

fn err(e: &Error) -> String {
    match e {
        Error::SqlInputError { .. } => "err(SqlInputError)".to_string(),
        _ => match (e.sqlite_error_code(), e.sqlite_extended_error_code()) {
            (Some(c), Some(x)) => format!("err({c:?},{x})"),
            _ => format!("err({e})"),
        },
    }
}

/// Ends the probe: the case proves nothing.
fn broken(why: &str) -> ! {
    println!("setup {why}");
    std::process::exit(3)
}

fn io<T>(what: &str, r: std::io::Result<T>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => broken(&format!("{what}: {e}")),
    }
}

/// No waiting: a lock that is held is an answer at once.
fn no_wait(r: Result<Connection>) -> Result<Connection> {
    let c = r?;
    c.busy_timeout(Duration::ZERO)?;
    Ok(c)
}

fn open_flags(path: &str, flags: OpenFlags) -> Result<Connection> {
    no_wait(match std::env::var("QA_VFS") {
        Ok(v) => Connection::open_with_flags_and_vfs(path, flags, v.as_str()),
        Err(_) => Connection::open_with_flags(path, flags),
    })
}

fn open(path: &str) -> Result<Connection> {
    open_flags(path, OpenFlags::default())
}

fn open_read_only(path: &str) -> Result<Connection> {
    open_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

fn open_uri(path: &str, parameters: &str) -> Result<Connection> {
    open(&format!("file:{path}?{parameters}"))
}

/// The same VFS on both engines.
fn open_vfs(path: &str, vfs: &str) -> Result<Connection> {
    no_wait(Connection::open_with_flags_and_vfs(
        path,
        OpenFlags::default(),
        vfs,
    ))
}

/// The first value of a query, or its error.
fn get(c: &Connection, sql: &str) -> String {
    match c.query_row(sql, [], |r| r.get::<_, Value>(0)) {
        Ok(Value::Integer(i)) => i.to_string(),
        Ok(Value::Text(s)) => s,
        Ok(v) => format!("{v:?}"),
        Err(e) => err(&e),
    }
}

fn count(c: &Connection) -> String {
    get(c, "SELECT count(*) FROM t")
}

fn sql(c: &Connection, s: &str) -> String {
    match c.execute_batch(s) {
        Ok(()) => "ok".to_string(),
        Err(e) => err(&e),
    }
}

fn insert(c: &Connection) -> String {
    match c.execute("INSERT INTO t VALUES (9)", []) {
        Ok(n) => format!("ok{n}"),
        Err(e) => err(&e),
    }
}

fn open_and(r: Result<Connection>, f: impl Fn(&Connection) -> String) -> String {
    match r {
        Ok(c) => f(&c),
        Err(e) => format!("open:{}", err(&e)),
    }
}

/// A database with the table t(x) and two rows, closed again.
fn make(path: &str) -> Result<()> {
    open(path)?.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1), (2);")
}

fn make_wal(path: &str) -> Result<()> {
    let c = open(path)?;
    if get(&c, "PRAGMA journal_mode=WAL") != "wal" {
        broken("journal_mode=WAL refused");
    }
    c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1), (2);")
}

fn chmod(path: &str, mode: u32) {
    io(
        "chmod",
        fs::set_permissions(path, fs::Permissions::from_mode(mode)),
    );
}

/// Takes the right to write a file; as root that has no effect.
fn deny_writing(path: &str) {
    chmod(path, 0o444);
    if fs::OpenOptions::new().write(true).open(path).is_ok() {
        broken("this user may write a file of mode 0444 (root?)");
    }
}

/// Takes the right to make and remove files in a directory.
fn deny_writing_dir(path: &str) {
    chmod(path, 0o555);
    if fs::File::create(format!("{path}/probe")).is_ok() {
        broken("this user may write a directory of mode 0555 (root?)");
    }
}

/// The names in a directory, in order.
fn names(dir: &str) -> String {
    let mut v: Vec<String> = io("read_dir", fs::read_dir(dir))
        .map(|e| io("read_dir", e).file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    format!("[{}]", v.join(","))
}

fn exists(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// This program again as another process: one operation on a file, with the
/// VFS `vfs`, or "-" for the engine's own.
fn child(op: &str, path: &str, vfs: &str) -> String {
    let exe = io("current_exe", std::env::current_exe());
    let out = std::process::Command::new(exe)
        .args(["child", path, op, vfs])
        .output();
    let out = io("child", out);
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn child_main(path: &str, op: &str, vfs: &str) -> String {
    let c = if vfs == "-" {
        open(path)
    } else {
        open_vfs(path, vfs)
    };
    open_and(c, |c| match op {
        "insert" => insert(c),
        "read" => count(c),
        _ => "unknown operation".to_string(),
    })
}

/// A directory with h.db and its journal as a crash in the middle of a
/// transaction leaves them: 300 rows of 1, some of them 0 in the file.
fn make_hot(dir: &str) -> Result<String> {
    let live_dir = format!("{dir}/live");
    let hot_dir = format!("{dir}/hot");
    io("mkdir", fs::create_dir(&live_dir));
    io("mkdir", fs::create_dir(&hot_dir));
    let live = format!("{live_dir}/h.db");
    let c = open(&live)?;
    c.execute_batch(
        "PRAGMA page_size=1024; CREATE TABLE t(x, p);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<300)
         INSERT INTO t SELECT 1, printf('%0500d', i) FROM n;
         PRAGMA cache_size=10; BEGIN; UPDATE t SET x=0;",
    )?;
    let hot = format!("{hot_dir}/h.db");
    io("copy", fs::copy(&live, &hot));
    io(
        "copy",
        fs::copy(format!("{live}-journal"), format!("{hot}-journal")),
    );
    // (the original must see a file that needs its journal)
    let raw = open_uri(&hot, "immutable=1")?;
    if get(&raw, "SELECT min(x) FROM t") != "0" {
        broken("the copied file has nothing of the transaction");
    }
    drop(raw);
    drop(c);
    Ok(hot)
}

const HOT: &str = "SELECT count(*) || '/' || sum(x) FROM t";

fn hot(r: Result<Connection>, path: &str) -> String {
    let first = open_and(r, |c| get(c, HOT));
    format!(
        "read={first} journal_left={}",
        exists(&format!("{path}-journal"))
    )
}

/// A WAL database with four rows, two of them only in the WAL, as a crash
/// leaves it (without -shm), in a directory of its own.
fn make_crashed_wal(dir: &str) -> Result<String> {
    let live = format!("{dir}/live.db");
    make_wal(&live)?;
    let c = open(&live)?;
    c.execute_batch("INSERT INTO t VALUES (3), (4)")?;
    let into = format!("{dir}/crashed");
    io("mkdir", fs::create_dir(&into));
    let p = format!("{into}/w.db");
    io("copy", fs::copy(&live, &p));
    io("copy", fs::copy(format!("{live}-wal"), format!("{p}-wal")));
    drop(c);
    Ok(p)
}

/// `a` writes in a transaction, `other` uses the same file and lets it go:
/// another process must still be refused.
fn lock_kept(db: &str, other: impl Fn(&Connection) -> String) -> Result<String> {
    make(db)?;
    let a = open(db)?;
    a.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (3)")?;
    let o = other(&a);
    let c = child("insert", db, "-");
    let commit = sql(&a, "COMMIT");
    let rows = count(&a);
    drop(a);
    Ok(format!(
        "other={o} child={c} commit={commit} rows={rows} child_after_close={}",
        child("insert", db, "-")
    ))
}

/// Locks between two processes that both name the VFS.
fn two_processes(db: &str, dir: &str, vfs: &str) -> Result<String> {
    let a = open_vfs(db, vfs)?;
    a.execute_batch("CREATE TABLE t(x)")?;
    let mut out = vec![format!("idle:{}", child("insert", db, vfs))];
    out.push(format!("rows:{}", count(&a)));
    a.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (1)")?;
    out.push(format!(
        "in_write:{},{}",
        child("read", db, vfs),
        child("insert", db, vfs)
    ));
    out.push(sql(&a, "COMMIT"));
    a.execute_batch("BEGIN; SELECT count(*) FROM t")?;
    out.push(format!(
        "in_read:{},{}",
        child("read", db, vfs),
        child("insert", db, vfs)
    ));
    out.push(sql(&a, "COMMIT"));
    out.push(sql(&a, "BEGIN EXCLUSIVE"));
    out.push(format!("in_exclusive:{}", child("read", db, vfs)));
    out.push(sql(&a, "COMMIT"));
    out.push(format!("rows:{}", count(&a)));
    drop(a);
    out.push(format!("closed:{}", child("insert", db, vfs)));
    out.push(names(dir));
    Ok(out.join(" "))
}

const NOON: &str = "SELECT datetime('2024-01-15 12:00:00','localtime')";

fn run(case: &str, dir: &str) -> Result<String> {
    let db = format!("{dir}/a.db");
    let db = db.as_str();
    let second = format!("{dir}/b.db");
    let second = second.as_str();
    Ok(match case {
        "control_version" => rusqlite::version().to_string(),
        "control_read_write_reopen" => {
            make(db)?;
            let c = open(db)?;
            format!("{} {} {}", insert(&c), count(&c), names(dir))
        }

        // ---- a file that was read-only when this process first opened it
        "writable_after_first_open" => {
            make(db)?;
            deny_writing(db);
            let a = open(db)?;
            let first = count(&a);
            chmod(db, 0o644);
            let b = open(db)?;
            let (read, write) = (count(&b), insert(&b));
            format!("a={first} b_read={read} b_insert={write} a={}", count(&a))
        }
        "writable_after_first_open_attach" => {
            make(db)?;
            deny_writing(db);
            let c = open(second)?;
            c.execute("ATTACH ?1 AS x", [db])?;
            let first = get(&c, "SELECT count(*) FROM x.t");
            chmod(db, 0o644);
            c.execute("ATTACH ?1 AS y", [db])?;
            let read = get(&c, "SELECT count(*) FROM y.t");
            let write = sql(&c, "INSERT INTO y.t VALUES (3)");
            format!("x={first} y_read={read} y_insert={write}")
        }
        "writable_after_first_open_wal" => {
            make_wal(db)?;
            deny_writing(db);
            let a = open(db)?;
            let first = count(&a);
            chmod(db, 0o644);
            let b = open(db)?;
            let (read, write) = (count(&b), insert(&b));
            format!("a={first} b_read={read} b_insert={write} a={}", count(&a))
        }
        "control_writable_after_first_closed" => {
            make(db)?;
            deny_writing(db);
            let first = count(&open(db)?);
            chmod(db, 0o644);
            let b = open(db)?;
            format!("a={first} b_read={} b_insert={}", count(&b), insert(&b))
        }
        // the other way round: the first descriptor may write
        "read_only_after_first_open" => {
            make(db)?;
            let a = open(db)?;
            let first = insert(&a);
            deny_writing(db);
            let b = open(db)?;
            let (read, write) = (count(&b), insert(&b));
            drop(b);
            format!("a={first} b_read={read} b_insert={write} a={}", insert(&a))
        }

        // ---- one file under two names
        "hard_link_second_name" => {
            make(db)?;
            let a = open(db)?;
            let first = count(&a);
            io("link", fs::hard_link(db, second));
            let b = open(second)?;
            let (read, write) = (count(&b), insert(&b));
            format!("a={first} b_read={read} b_insert={write} a={}", count(&a))
        }
        "control_hard_link_first_closed" => {
            make(db)?;
            io("link", fs::hard_link(db, second));
            let first = insert(&open(db)?);
            let b = open(second)?;
            format!("a={first} b_read={} b_insert={}", count(&b), insert(&b))
        }
        "renamed_open_new_name" => {
            make(db)?;
            let a = open(db)?;
            let first = count(&a);
            io("rename", fs::rename(db, second));
            let b = open(second)?;
            let (read, write) = (count(&b), insert(&b));
            format!("a={first} b_read={read} b_insert={write} a={}", count(&a))
        }
        "renamed_write_through_old" => {
            make(db)?;
            let a = open(db)?;
            let first = count(&a);
            io("rename", fs::rename(db, second));
            let (read, write) = (count(&a), insert(&a));
            format!("a={first} read={read} insert={write} {}", names(dir))
        }
        "deleted_write_through_old" => {
            make(db)?;
            let a = open(db)?;
            let first = count(&a);
            io("remove", fs::remove_file(db));
            let (read, write) = (count(&a), insert(&a));
            format!("a={first} read={read} insert={write} {}", names(dir))
        }
        "replaced_by_rename" => {
            make(db)?;
            make(second)?;
            let filled = insert(&open(second)?);
            let a = open(db)?;
            let first = count(&a);
            io("rename", fs::rename(second, db));
            let b = open(db)?;
            let new = count(&b);
            let old = count(&a);
            let write_new = insert(&b);
            let write_old = insert(&a);
            format!(
                "filled={filled} a={first} b={new} a={old} b_insert={write_new} a_insert={write_old} b={}",
                count(&b)
            )
        }
        "symlink_and_real_name" => {
            make(db)?;
            io("symlink", symlink("a.db", second));
            let a = open(db)?;
            let b = open(second)?;
            a.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (3)")?;
            let during = names(dir);
            let (read, write) = (count(&b), insert(&b));
            let commit = sql(&a, "COMMIT");
            format!(
                "{during} b_read={read} b_insert={write} commit={commit} b={}",
                insert(&b)
            )
        }
        "symlink_to_missing_file" => {
            io("symlink", symlink("a.db", second));
            let r = open_and(open(second), |c| sql(c, "CREATE TABLE t(x)"));
            format!("{r} {}", names(dir))
        }
        "symlink_nofollow_flag" => {
            make(db)?;
            io("symlink", symlink("a.db", second));
            let f = OpenFlags::default() | OpenFlags::SQLITE_OPEN_NOFOLLOW;
            format!(
                "link={} file={}",
                open_and(open_flags(second, f), count),
                open_and(open_flags(db, f), count)
            )
        }
        "symlink_loop" => {
            io("symlink", symlink("a.db", second));
            io("symlink", symlink("b.db", db));
            open_and(open(db), |c| sql(c, "CREATE TABLE t(x)"))
        }

        // ---- the lock of a write transaction while other descriptors come and go
        "lock_kept_after_closing_read_write" => lock_kept(db, |_| open_and(open(db), count))?,
        "lock_kept_after_closing_flag_read_only" => {
            lock_kept(db, |_| open_and(open_read_only(db), count))?
        }
        "lock_kept_after_closing_uri_read_only" => {
            lock_kept(db, |_| open_and(open_uri(db, "mode=ro"), count))?
        }
        "lock_kept_after_closing_unread" => {
            lock_kept(db, |_| open_and(open_uri(db, "mode=ro"), |_| "-".into()))?
        }
        "lock_kept_after_closing_through_symlink" => {
            io("symlink", symlink("a.db", second));
            lock_kept(db, |_| open_and(open_uri(second, "mode=ro"), count))?
        }
        "lock_kept_after_closing_two_read_only" => lock_kept(db, |_| {
            let one = open_uri(db, "mode=ro");
            let two = open_and(open_read_only(db), count);
            format!("{two},{}", open_and(one, count))
        })?,
        "lock_exclusive_after_read_only_refused" => {
            make(db)?;
            let a = open(db)?;
            a.execute_batch("BEGIN EXCLUSIVE; INSERT INTO t VALUES (3)")?;
            let o = open_and(open_uri(db, "mode=ro"), count);
            let c = child("read", db, "-");
            format!("other={o} child={c} commit={}", sql(&a, "COMMIT"))
        }
        "lock_free_when_read_only_closed_last" => {
            make(db)?;
            let a = open(db)?;
            let b = open_uri(db, "mode=ro")?;
            let first = format!("{},{}", insert(&a), count(&b));
            drop(a);
            let left = count(&b);
            drop(b);
            format!("{first} b={left} child={}", child("insert", db, "-"))
        }
        "read_only_reader_blocks_commit" => {
            make(db)?;
            let a = open(db)?;
            let b = open_uri(db, "mode=ro")?;
            b.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            let begin = sql(&a, "BEGIN IMMEDIATE; INSERT INTO t VALUES (3)");
            let commit = sql(&a, "COMMIT");
            // (the waiting writer keeps new readers out)
            let third = open_and(open_uri(db, "mode=ro"), count);
            let end = sql(&b, "COMMIT");
            let again = sql(&a, "COMMIT");
            format!(
                "begin={begin} commit={commit} third={third} end={end} commit={again} b={}",
                count(&b)
            )
        }

        // ---- the same VFS by name on both engines, two processes
        "vfs_unix_two_processes" => two_processes(db, dir, "unix")?,
        "vfs_unix_dotfile_two_processes" => two_processes(db, dir, "unix-dotfile")?,
        "vfs_unix_excl_two_processes" => {
            let a = open_vfs(db, "unix-excl")?;
            a.execute_batch("CREATE TABLE t(x)")?;
            let open_too = child("read", db, "unix-excl");
            let rows = insert(&a);
            drop(a);
            format!(
                "child={open_too} insert={rows} child_after={}",
                child("insert", db, "unix-excl")
            )
        }
        "vfs_unix_none_two_processes" => {
            let a = open_vfs(db, "unix-none")?;
            a.execute_batch("CREATE TABLE t(x)")?;
            let one = child("insert", db, "unix-none");
            let rows = count(&a);
            a.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            let two = child("insert", db, "unix-none");
            let end = sql(&a, "COMMIT");
            format!("{one} rows={rows} {two} {end} rows={}", count(&a))
        }
        "vfs_unix_lock_kept_after_closing_read_only" => {
            make(db)?;
            let a = open_vfs(db, "unix")?;
            a.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (3)")?;
            let uri = format!("file:{db}?mode=ro");
            let o = open_and(open_vfs(&uri, "unix"), count);
            let busy = child("insert", db, "unix");
            let commit = sql(&a, "COMMIT");
            // both stay open and idle: the file is free
            format!(
                "other={o} child={busy} commit={commit} child={}",
                child("insert", db, "unix")
            )
        }
        "vfs_unix_free_after_blocked_commit" => {
            make(db)?;
            let a = open_vfs(db, "unix")?;
            let b = open_vfs(&format!("file:{db}?mode=ro"), "unix")?;
            b.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            a.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (3)")?;
            let commit = sql(&a, "COMMIT");
            let pending = child("read", db, "unix");
            let rollback = sql(&a, "ROLLBACK");
            let while_read = child("insert", db, "unix");
            let end = sql(&b, "COMMIT");
            format!(
                "commit={commit} child={pending} rollback={rollback} child={while_read} end={end} child={}",
                child("insert", db, "unix")
            )
        }

        // ---- a write-ahead log within this process
        "wal_read_only_follows_writer" => {
            make_wal(db)?;
            let a = open(db)?;
            let b = open_uri(db, "mode=ro")?;
            let mut out = vec![insert(&a), count(&b)];
            b.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            out.push(insert(&a));
            out.push(count(&b));
            out.push(sql(&b, "COMMIT"));
            out.push(count(&b));
            out.push(get(&a, "PRAGMA wal_checkpoint(TRUNCATE)"));
            out.push(count(&b));
            out.push(insert(&b));
            drop(b);
            out.push(insert(&a));
            drop(a);
            out.push(names(dir));
            out.join(" ")
        }
        "wal_read_only_first_then_writer" => {
            make_wal(db)?;
            let b = open_read_only(db)?;
            let mut out = vec![count(&b)];
            let a = open(db)?;
            out.push(insert(&a));
            out.push(count(&b));
            drop(a);
            out.push(count(&b));
            let a = open(db)?;
            out.push(insert(&a));
            out.push(count(&b));
            drop(b);
            drop(a);
            out.push(names(dir));
            out.push(open_and(open(db), count));
            out.join(" ")
        }
        "wal_read_only_closed_last" => {
            make_wal(db)?;
            let a = open(db)?;
            let b = open_uri(db, "mode=ro")?;
            let mut out = vec![count(&b), insert(&a)];
            drop(a);
            out.push(count(&b));
            drop(b);
            out.push(names(dir));
            out.push(open_and(open(db), insert));
            out.push(names(dir));
            out.join(" ")
        }
        "wal_vfs_unix_one_process" => {
            let a = open_vfs(db, "unix")?;
            let mut out = vec![get(&a, "PRAGMA journal_mode=WAL")];
            a.execute_batch("CREATE TABLE t(x)")?;
            let b = open_vfs(db, "unix")?;
            out.push(insert(&b));
            out.push(count(&a));
            a.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (1)")?;
            out.push(insert(&b));
            out.push(count(&b));
            out.push(sql(&a, "COMMIT"));
            out.push(count(&b));
            out.push(get(&b, "PRAGMA journal_mode=DELETE"));
            drop(a);
            out.push(get(&b, "PRAGMA journal_mode=DELETE"));
            out.push(names(dir));
            out.join(" ")
        }

        // ---- a write-ahead log left by a crash
        "wal_crashed_read_write" => {
            let p = make_crashed_wal(dir)?;
            let r = open_and(open(&p), count);
            format!("{r} {}", names(&format!("{dir}/crashed")))
        }
        "wal_crashed_mode_ro" => {
            let p = make_crashed_wal(dir)?;
            let r = open_and(open_uri(&p, "mode=ro"), count);
            format!("{r} then={}", open_and(open(&p), insert))
        }
        "wal_crashed_immutable" => {
            let p = make_crashed_wal(dir)?;
            let r = open_and(open_uri(&p, "immutable=1"), count);
            format!("{r} {}", names(&format!("{dir}/crashed")))
        }
        "wal_crashed_readonly_shm" => {
            let p = make_crashed_wal(dir)?;
            open_and(open_uri(&p, "mode=ro&readonly_shm=1"), count)
        }
        "wal_crashed_directory_not_writable" => {
            let p = make_crashed_wal(dir)?;
            let d = format!("{dir}/crashed");
            deny_writing_dir(&d);
            let rw = open_and(open(&p), count);
            let ro = open_and(open_uri(&p, "mode=ro"), count);
            chmod(&d, 0o755);
            format!("rw={rw} ro={ro}")
        }
        "wal_directory_not_writable" => {
            let d = format!("{dir}/d");
            io("mkdir", fs::create_dir(&d));
            let p = format!("{d}/w.db");
            make_wal(&p)?;
            deny_writing_dir(&d);
            let rw = open_and(open(&p), |c| format!("{},{}", count(c), insert(c)));
            let ro = open_and(open_uri(&p, "mode=ro"), count);
            let im = open_and(open_uri(&p, "immutable=1"), count);
            chmod(&d, 0o755);
            format!("rw={rw} ro={ro} immutable={im}")
        }
        "directory_not_writable" => {
            let d = format!("{dir}/d");
            io("mkdir", fs::create_dir(&d));
            let p = format!("{d}/w.db");
            make(&p)?;
            deny_writing_dir(&d);
            let c = open(&p)?;
            let mut out = vec![count(&c), insert(&c)];
            out.push(get(&c, "PRAGMA journal_mode=MEMORY"));
            out.push(insert(&c));
            out.push(get(&c, "PRAGMA journal_mode=PERSIST"));
            out.push(insert(&c));
            drop(c);
            out.push(open_and(open(&format!("{d}/new.db")), |c| {
                sql(c, "CREATE TABLE t(x)")
            }));
            chmod(&d, 0o755);
            out.join(" ")
        }

        // ---- a hot journal
        "hot_journal_read_write" => {
            let p = make_hot(dir)?;
            hot(open(&p), &p)
        }
        "hot_journal_uri_mode_ro" => {
            let p = make_hot(dir)?;
            hot(open_uri(&p, "mode=ro"), &p)
        }
        "hot_journal_file_not_writable" => {
            let p = make_hot(dir)?;
            deny_writing(&p);
            hot(open(&p), &p)
        }
        "hot_journal_immutable" => {
            // (how many rows were written is not ours to compare: are there any)
            let p = make_hot(dir)?;
            let r = open_and(open_uri(&p, "immutable=1"), |c| {
                get(c, "SELECT sum(x)<300 FROM t")
            });
            format!(
                "changed={r} journal_left={}",
                exists(&format!("{p}-journal"))
            )
        }
        "hot_journal_read_only_then_read_write" => {
            let p = make_hot(dir)?;
            let ro = open_uri(&p, "mode=ro")?;
            let before = get(&ro, HOT);
            let rw = hot(open(&p), &p);
            format!("ro={before} rw:{rw} ro={}", get(&ro, HOT))
        }
        "hot_journal_through_symlink" => {
            let p = make_hot(dir)?;
            let link = format!("{dir}/link.db");
            io("symlink", symlink("hot/h.db", &link));
            hot(open(&link), &p)
        }
        "hot_journal_directory_not_writable" => {
            let p = make_hot(dir)?;
            let d = format!("{dir}/hot");
            deny_writing_dir(&d);
            let r = hot(open(&p), &p);
            chmod(&d, 0o755);
            r
        }
        "hot_journal_cut_short" => {
            let p = make_hot(dir)?;
            let j = format!("{p}-journal");
            let f = io("open", fs::OpenOptions::new().write(true).open(&j));
            io("cut", f.set_len(700));
            drop(f);
            let r = open_and(open(&p), |c| {
                get(c, "SELECT count(*) || ',' || (sum(x)<300) FROM t")
            });
            format!("read={r} journal_left={}", exists(&j))
        }
        "journal_that_is_none" => {
            let mut out = Vec::new();
            for (name, bytes) in [
                ("empty", vec![]),
                (
                    "text",
                    b"not a journal, only a text of some length here".to_vec(),
                ),
                ("zeros", vec![0u8; 1024]),
            ] {
                let p = format!("{dir}/{name}.db");
                make(&p)?;
                io("write", fs::write(format!("{p}-journal"), bytes));
                let ro = open_and(open_uri(&p, "mode=ro"), count);
                let rw = open_and(open(&p), count);
                let left = exists(&format!("{p}-journal"));
                out.push(format!("{name}:ro={ro},rw={rw},left={left}"));
            }
            out.join(" ")
        }

        // ---- things that are no database, or cannot be opened
        "open_odd_paths" => {
            let table = |p: &str| open_and(open(p), |c| sql(c, "CREATE TABLE t(x)"));
            let mut out = vec![format!("directory:{}", table(dir))];
            make(db)?;
            out.push(format!("slash_after_file:{}", table(&format!("{db}/"))));
            out.push(format!("below_file:{}", table(&format!("{db}/x.db"))));
            out.push(format!(
                "missing_parent:{}",
                table(&format!("{dir}/no/x.db"))
            ));
            io("write", fs::write(second, b""));
            out.push(format!("empty_file:{}", table(second)));
            let text = format!("{dir}/text.db");
            io("write", fs::write(&text, vec![b'x'; 2000]));
            out.push(format!("text:{}", table(&text)));
            chmod(db, 0);
            if fs::File::open(db).is_ok() {
                broken("this user may read a file of mode 0000 (root?)");
            }
            out.push(format!("mode_0000:{}", open_and(open(db), count)));
            out.join(" ")
        }
        "open_long_paths" => {
            let mut out = Vec::new();
            for parts in [1, 3] {
                let mut d = dir.to_string();
                for _ in 0..parts {
                    d = format!("{d}/{}", "n".repeat(240));
                    let _ = fs::create_dir(&d);
                }
                let p = format!("{d}/x.db");
                out.push(open_and(open(&p), |c| {
                    format!(
                        "{},{}",
                        sql(c, "CREATE TABLE t(x); INSERT INTO t VALUES (1)"),
                        count(c)
                    )
                }));
            }
            out.join(" ")
        }

        // ---- TZ changed while the program runs. (localtime_r, which SQLite
        // calls, need not look at TZ again; nothing here calls tzset.)
        "tz_changed_same_connection" => {
            std::env::set_var("TZ", "UTC0");
            let c = Connection::open_in_memory()?;
            let one = get(&c, NOON);
            std::env::set_var("TZ", "CET-1");
            let two = get(&c, NOON);
            std::env::remove_var("TZ");
            format!("UTC0:{one} CET-1:{two} unset:{}", get(&c, NOON))
        }
        "tz_changed_new_connection" => {
            std::env::set_var("TZ", "UTC0");
            let one = get(&Connection::open_in_memory()?, NOON);
            std::env::set_var("TZ", "CET-1");
            let two = get(&Connection::open_in_memory()?, NOON);
            format!("UTC0:{one} CET-1:{two}")
        }
        "control_tz_set_before_first_use" => {
            std::env::set_var("TZ", "CET-1");
            let c = Connection::open_in_memory()?;
            format!("{} {}", get(&c, NOON), get(&c, NOON))
        }
        other => broken(&format!("unknown case {other}")),
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args[1] == "child" {
        println!("{}", child_main(&args[2], &args[3], &args[4]));
        return;
    }
    if !Path::new(&args[2]).is_dir() {
        broken("no directory");
    }
    match run(&args[1], &args[2]) {
        Ok(s) => println!("{}", s.replace(['\t', '\n'], " ")),
        Err(e) => broken(&err(&e)),
    }
}
