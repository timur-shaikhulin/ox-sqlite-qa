//! rusqlite's API: locks and waiting, interrupt, hooks, errors. One case per
//! process: `api-probe CASE DIR` prints one line. Values that depend on
//! timing (how often something ran) are printed as "is it what one run
//! gives", never as a count.
//! Exit 3: a step that is not the one under test failed.
use rusqlite::functions::FunctionFlags;
use rusqlite::hooks::Action;
use rusqlite::{Connection, Error, OpenFlags, Result};
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

/// The codes. A syntax error is named by its variant (the case
/// `error_code_of_sql_input_error` compares what the methods say of it).
fn err(e: &Error) -> String {
    match e {
        Error::SqlInputError { .. } => "err(SqlInputError)".to_string(),
        _ => match (e.sqlite_error_code(), e.sqlite_extended_error_code()) {
            (Some(c), Some(x)) => format!("err({c:?},{x})"),
            _ => format!("err({e})"),
        },
    }
}

fn val<T: std::fmt::Debug>(r: Result<T>) -> String {
    match r {
        Ok(v) => format!("{v:?}"),
        Err(e) => err(&e),
    }
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Opens a file with the default flags. QA_VFS (set for the original only,
/// see part.sh) names the VFS; without it the library's default is used.
fn open(path: &str) -> Result<Connection> {
    match std::env::var("QA_VFS") {
        Ok(v) => Connection::open_with_flags_and_vfs(path, OpenFlags::default(), v.as_str()),
        Err(_) => Connection::open(path),
    }
}

fn open_read_only(path: &str) -> Result<Connection> {
    let f = OpenFlags::SQLITE_OPEN_READ_ONLY;
    match std::env::var("QA_VFS") {
        Ok(v) => Connection::open_with_flags_and_vfs(path, f, v.as_str()),
        Err(_) => Connection::open_with_flags(path, f),
    }
}

fn count(c: &Connection) -> Result<i64> {
    c.query_row("SELECT count(*) FROM t", [], |r| r.get(0))
}

fn joined<T>(h: thread::JoinHandle<T>) -> T {
    match h.join() {
        Ok(v) => v,
        Err(p) => std::panic::resume_unwind(p),
    }
}

/// INSERT ... RETURNING through query_map in a thread of its own, while
/// another connection reads (its transaction ends after 400 ms) or not.
fn returning(db: &str, with_reader: bool) -> Result<String> {
    let reader = open(db)?;
    reader.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x)")?;
    let writer = open(db)?;
    if with_reader {
        reader.execute_batch("BEGIN; SELECT count(*) FROM t")?;
    }
    let h = thread::spawn(move || -> Result<Vec<i64>> {
        let mut s = writer.prepare("INSERT INTO t(x) VALUES ('p'),('q') RETURNING id")?;
        let ids: Result<Vec<i64>> = s.query_map([], |r| r.get(0))?.collect();
        ids
    });
    if with_reader {
        thread::sleep(ms(400));
        reader.execute_batch("COMMIT")?;
    }
    let ids = joined(h);
    let once = match &ids {
        Ok(v) => (v.len() == 2).to_string(),
        Err(e) => err(e),
    };
    Ok(format!(
        "each_row_returned_once={once} table_rows={}",
        val(count(&reader))
    ))
}

/// A write that calls a user function, on a connection with hooks, while
/// another connection reads for 400 ms.
fn waiting_write(db: &str, with_reader: bool, explicit: bool) -> Result<String> {
    let reader = open(db)?;
    reader.execute_batch("CREATE TABLE t(x)")?;
    let mut w = open(db)?;
    let counter = || Arc::new(AtomicI64::new(0));
    let (f, u, r) = (counter(), counter(), counter());
    let (f1, u1, r1) = (f.clone(), u.clone(), r.clone());
    w.create_scalar_function("next_id", 0, FunctionFlags::SQLITE_UTF8, move |_| {
        Ok(f1.fetch_add(1, SeqCst) + 1)
    })?;
    w.update_hook(Some(move |_: Action, _: &str, _: &str, _: i64| {
        u1.fetch_add(1, SeqCst);
    }))?;
    w.rollback_hook(Some(move || {
        r1.fetch_add(1, SeqCst);
    }))?;
    if with_reader {
        reader.execute_batch("BEGIN; SELECT count(*) FROM t")?;
    }
    let h = thread::spawn(move || -> Result<usize> {
        if explicit {
            w.execute_batch("BEGIN")?;
            let n = w.execute("INSERT INTO t VALUES (next_id())", [])?;
            w.execute_batch("COMMIT")?;
            Ok(n)
        } else {
            w.execute("INSERT INTO t VALUES (next_id())", [])
        }
    });
    if with_reader {
        thread::sleep(ms(400));
        reader.execute_batch("COMMIT")?;
    }
    let insert = val(joined(h));
    let stored = val(
        reader.query_row("SELECT count(*) = 1 AND min(x) = 1 FROM t", [], |r| {
            r.get::<_, bool>(0)
        }),
    );
    Ok(format!(
        "insert={insert} stored_one_row_of_1={stored} function_once={} update_hook_once={} rollback_hook_never={}",
        f.load(SeqCst) == 1,
        u.load(SeqCst) == 1,
        r.load(SeqCst) == 0
    ))
}

/// A write waits for reader 1; a second reader comes while it waits and
/// keeps its transaction open until the write has ended.
fn writer_and_readers(db: &str, second: bool) -> Result<String> {
    let r1 = open(db)?;
    r1.execute_batch("CREATE TABLE t(x)")?;
    let w = open(db)?;
    let r2 = open(db)?;
    r1.execute_batch("BEGIN; SELECT count(*) FROM t")?;
    let hw = thread::spawn(move || val(w.execute("INSERT INTO t VALUES (1)", [])));
    thread::sleep(ms(500));
    let h2 = thread::spawn(move || -> Result<(Connection, String)> {
        if !second {
            return Ok((r2, "none".to_string()));
        }
        r2.execute_batch("BEGIN")?;
        let n = val(count(&r2));
        Ok((r2, n))
    });
    thread::sleep(ms(500));
    r1.execute_batch("COMMIT")?;
    let write = joined(hw);
    let (r2, saw) = joined(h2)?;
    drop(r2);
    Ok(format!(
        "write={write} second_reader_saw={saw} rows_after={}",
        val(count(&r1))
    ))
}

enum Second {
    /// `file:...?mode=ro`, opened and read
    UriRead,
    /// `file:...?mode=ro`, opened, nothing read
    UriNotRead,
    /// SQLITE_OPEN_READ_ONLY, opened and read
    FlagRead,
    /// attached to the writing connection with `?mode=ro`, read, detached
    Attach,
    None,
}

/// Another process inserts while a connection here has a write transaction
/// open; `second` was opened on the same file before.
fn second_process(db: &str, second: Second) -> Result<String> {
    let a = open(db)?;
    a.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);")?;
    let uri = format!("file:{db}?mode=ro");
    let mut attach = String::new();
    let other = match second {
        Second::UriRead => {
            let c = open(&uri)?;
            count(&c)?;
            Some(c)
        }
        Second::UriNotRead => Some(open(&uri)?),
        Second::FlagRead => {
            let c = open_read_only(db)?;
            count(&c)?;
            Some(c)
        }
        Second::Attach => {
            // (shown: were it refused, that would be another difference)
            let r = a.execute_batch(&format!(
                "ATTACH '{uri}' AS r; SELECT count(*) FROM r.t; DETACH r"
            ));
            attach = format!("attach={} ", val(r));
            None
        }
        Second::None => None,
    };
    a.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (100)")?;
    let exe = std::env::current_exe().expect("current_exe");
    let dir = Path::new(db).parent().expect("the case's directory");
    let child = match std::process::Command::new(exe)
        .arg("child_insert")
        .arg(dir)
        .output()
    {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Err(e) => format!("spawn: {e}"),
    };
    let commit = val(a.execute_batch("COMMIT"));
    drop((a, other));
    let rows = open(db).and_then(|c| {
        c.query_row(
            "SELECT group_concat(x) FROM (SELECT x FROM t ORDER BY x)",
            [],
            |r| r.get::<_, String>(0),
        )
    });
    Ok(format!(
        "{attach}other_process_insert={child} commit={commit} rows={}",
        val(rows)
    ))
}

/// INSERT with a commit hook, then a count.
fn commit_hook(hook: fn() -> bool) -> Result<String> {
    let mut c = Connection::open_in_memory()?;
    c.execute_batch("CREATE TABLE t(a)")?;
    c.commit_hook(Some(hook))?;
    let insert = val(c.execute("INSERT INTO t VALUES(1)", []));
    c.commit_hook(None::<fn() -> bool>)?;
    Ok(format!("insert={insert} rows={}", val(count(&c))))
}

fn progress_handler(handler: fn() -> bool) -> Result<String> {
    let mut c = Connection::open_in_memory()?;
    c.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES(1)")?;
    c.progress_handler(1, Some(handler))?;
    Ok(format!("query={}", val(count(&c))))
}

/// `execute` of one statement; the write before it changed one row.
fn execute(sql: &str) -> Result<String> {
    let c = Connection::open_in_memory()?;
    c.execute_batch(
        "CREATE TABLE p(id INTEGER PRIMARY KEY); CREATE TABLE c(p REFERENCES p(id)); \
         INSERT INTO p VALUES(1); INSERT INTO c VALUES(1);",
    )?;
    Ok(format!("execute={}", val(c.execute(sql, []))))
}

const TWO_ROWS: &str =
    "CREATE TABLE t(a,b); INSERT INTO t VALUES(1,10); INSERT INTO t VALUES(2,20);";

fn run(case: &str, dir: &Path) -> Result<String> {
    let db = dir.join("a.db").to_str().expect("a UTF-8 path").to_string();
    let db = db.as_str();
    Ok(match case {
        "version" => rusqlite::version().to_string(),

        // ---- RETURNING while another connection reads
        "returning_waits_for_reader" => returning(db, true)?,
        "control_returning_no_reader" => returning(db, false)?,
        // the reader stays: the busy timeout must end the statement
        "returning_busy_timeout_reader_stays" => {
            let reader = open(db)?;
            reader.execute_batch("CREATE TABLE t(x)")?;
            let writer = open(db)?;
            writer.busy_timeout(ms(100))?;
            reader.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            let mut s = writer.prepare("INSERT INTO t(x) VALUES ('r') RETURNING x")?;
            // (a bound: it must not run for ever)
            let got: Vec<String> = s
                .query_map([], |r| r.get::<_, String>(0))?
                .take(500)
                .map(val)
                .collect();
            let ok = got.iter().filter(|r| !r.starts_with("err")).count();
            let errors: Vec<&String> = got.iter().filter(|r| r.starts_with("err")).collect();
            format!("rows={ok} errors={errors:?}")
        }
        "control_plain_insert_busy_timeout_reader_stays" => {
            let reader = open(db)?;
            reader.execute_batch("CREATE TABLE t(x)")?;
            let writer = open(db)?;
            writer.busy_timeout(ms(100))?;
            reader.execute_batch("BEGIN; SELECT count(*) FROM t")?;
            format!(
                "insert={}",
                val(writer.execute("INSERT INTO t(x) VALUES ('r')", []))
            )
        }

        // ---- a write that waits is one run of the statement
        "autocommit_write_waits_for_reader_runs_once" => waiting_write(db, true, false)?,
        "explicit_transaction_waits_for_reader_runs_once" => waiting_write(db, true, true)?,
        "control_autocommit_write_no_reader" => waiting_write(db, false, false)?,

        // ---- a waiting writer keeps new readers out
        "writer_not_starved_by_new_reader" => writer_and_readers(db, true)?,
        "control_writer_waits_for_one_reader" => writer_and_readers(db, false)?,

        // ---- another process during a write transaction
        "second_process_write_after_uri_ro_read" => second_process(db, Second::UriRead)?,
        "second_process_write_after_attach_uri_ro_read" => second_process(db, Second::Attach)?,
        "control_second_process_write_uri_ro_not_read" => second_process(db, Second::UriNotRead)?,
        "control_second_process_write_open_flag_read_only" => second_process(db, Second::FlagRead)?,
        "control_second_process_write_one_connection" => second_process(db, Second::None)?,
        "child_insert" => {
            let c = open(db)?;
            c.busy_timeout(ms(300))?;
            val(c.execute("INSERT INTO t VALUES (200)", []))
        }

        // ---- interrupt
        "interrupt_between_steps" => {
            let c = Connection::open_in_memory()?;
            c.execute_batch(TWO_ROWS)?;
            let handle = c.get_interrupt_handle();
            let mut stmt = c.prepare("SELECT a, b FROM t")?;
            let mut rows = stmt.query([])?;
            let first = val(rows.next().map(|r| r.is_some()));
            handle.interrupt();
            let second = val(rows.next().map(|r| r.is_some()));
            let third = val(rows.next().map(|r| r.is_some()));
            format!("before={first} after_interrupt={second} then={third}")
        }
        // no statement has been stepped: sqlite3_interrupt has no effect
        "interrupt_before_first_step" => {
            let c = Connection::open_in_memory()?;
            c.execute_batch(TWO_ROWS)?;
            let handle = c.get_interrupt_handle();
            let mut stmt = c.prepare("SELECT count(*) FROM t WHERE a > 0")?;
            let mut rows = stmt.query([])?;
            handle.interrupt();
            let r = val(rows.next().map(|r| r.is_some()));
            format!("row={r}")
        }
        "control_steps_without_interrupt" => {
            let c = Connection::open_in_memory()?;
            c.execute_batch(TWO_ROWS)?;
            let _handle = c.get_interrupt_handle();
            let mut stmt = c.prepare("SELECT a, b FROM t")?;
            let mut rows = stmt.query([])?;
            let mut out = Vec::new();
            for _ in 0..3 {
                out.push(val(rows.next().map(|r| r.is_some())));
            }
            out.join(",")
        }
        "control_interrupt_long_query_from_thread" => {
            let c = Connection::open_in_memory()?;
            let handle = c.get_interrupt_handle();
            let (tx, rx) = mpsc::channel::<()>();
            // again and again: one sent before the query starts has no effect
            let h = thread::spawn(move || {
                while let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(ms(20)) {
                    handle.interrupt();
                }
            });
            let r = c.query_row(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n) SELECT count(*) FROM n",
                [],
                |r| r.get::<_, i64>(0),
            );
            drop(tx);
            joined(h);
            format!("query={}", val(r))
        }

        // ---- Connection::execute
        "execute_foreign_key_check_no_rows" => execute("PRAGMA foreign_key_check")?,
        "execute_select_no_rows" => execute("SELECT id FROM p WHERE id = 99")?,
        "control_execute_select_with_row" => execute("SELECT id FROM p WHERE id = 1")?,
        "control_execute_update_no_match" => execute("UPDATE p SET id = 5 WHERE id = 99")?,

        // ---- hooks
        "commit_hook_panics" => commit_hook(|| panic!("hook"))?,
        "control_commit_hook_false" => commit_hook(|| false)?,
        "control_commit_hook_true" => commit_hook(|| true)?,
        "progress_handler_panics" => progress_handler(|| panic!("progress"))?,
        "control_progress_handler_false" => progress_handler(|| false)?,
        "control_progress_handler_true" => progress_handler(|| true)?,

        // ---- the code of an error
        "error_code_of_sql_input_error" => {
            let c = Connection::open_in_memory()?;
            let failed = c.prepare("SELECT * FROM missing").err();
            match failed {
                None => "prepared".to_string(),
                Some(e) => format!(
                    "{:?} {:?}",
                    e.sqlite_error_code(),
                    e.sqlite_extended_error_code()
                ),
            }
        }
        "control_text_of_sql_input_error" => {
            let c = Connection::open_in_memory()?;
            let failed = c.prepare("SELECT * FROM missing").err();
            match failed {
                None => "prepared".to_string(),
                Some(e) => format!("{} {e}", err(&e)),
            }
        }
        "control_error_code_of_constraint" => {
            let c = Connection::open_in_memory()?;
            c.execute_batch("CREATE TABLE t(a INTEGER PRIMARY KEY); INSERT INTO t VALUES(1)")?;
            match c.execute("INSERT INTO t VALUES(1)", []) {
                Ok(n) => format!("inserted {n}"),
                Err(e) => format!(
                    "{:?} {:?}",
                    e.sqlite_error_code(),
                    e.sqlite_extended_error_code()
                ),
            }
        }
        other => {
            println!("unknown case {other}");
            std::process::exit(3)
        }
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match run(&args[1], Path::new(&args[2])) {
        Ok(s) => println!("{}", s.replace(['\t', '\n'], " ")),
        Err(e) => {
            println!("setup {}", err(&e).replace(['\t', '\n'], " "));
            std::process::exit(3);
        }
    }
}
