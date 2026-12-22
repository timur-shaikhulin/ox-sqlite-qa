//! Speed of everyday rusqlite calls: `speed-probe CASE N ROUNDS BUDGET_S`.
//! Every round opens its own database and times the measured section only.
//! Prints RESULT <TAB> best time in microseconds <TAB> rounds done. No new
//! round starts once BUDGET_S seconds have passed, so a very slow engine does
//! fewer than ROUNDS.
use rusqlite::{Connection, Result, ToSql};
use std::hint::black_box;
use std::time::{Duration, Instant};

type Round = (String, Duration);

/// The codes only. `sqlite_error` also covers ox-rusqlite's `SqlInputError`,
/// which rusqlite without `modern_sqlite` reports as `SqliteFailure`.
fn err(e: &rusqlite::Error) -> String {
    match e.sqlite_error() {
        Some(f) => format!("err({:?},{})", f.code, f.extended_code),
        None => format!("err({e})"),
    }
}

fn text(c: &Connection, sql: &str) -> String {
    match c.query_row(sql, [], |r| r.get::<_, String>(0)) {
        Ok(v) => v,
        Err(e) => err(&e),
    }
}

/// The same version and build on both sides, or nothing here means anything.
fn version() -> Result<Round> {
    let db = Connection::open_in_memory()?;
    Ok((text(&db, "SELECT sqlite_source_id()"), Duration::ZERO))
}

/// `execute_batch` of a script, timed; then what is in the table.
fn batch(sql: &str) -> Result<Round> {
    let db = Connection::open_in_memory()?;
    let t = Instant::now();
    let r = db.execute_batch(sql);
    let d = t.elapsed();
    let r = match r {
        Ok(()) => "ok".to_string(),
        Err(e) => err(&e),
    };
    let rows = text(
        &db,
        "SELECT count(*) || ' rows, ' || coalesce(sum(length(a)), 0) || ' characters' FROM t",
    );
    Ok((format!("{r}, {rows}"), d))
}

fn short_statements(n: usize) -> String {
    let mut s = String::from("CREATE TABLE t(a);\nBEGIN;\n");
    for i in 0..n {
        s.push_str(&format!("INSERT INTO t VALUES({});\n", 100_000 + i));
    }
    s.push_str("COMMIT;\n");
    s
}

/// N statements of about 40 KB each.
fn long_statements(n: usize) -> String {
    let one = format!("INSERT INTO t VALUES('{}');\n", "x".repeat(40_000));
    format!("CREATE TABLE t(a);\nBEGIN;\n{}COMMIT;\n", one.repeat(n))
}

/// The script of `batch_tail` through the C API, NUL-terminated and without a
/// length, so SQLite never copies the rest of the text.
#[cfg(feature = "original")]
fn batch_c_loop(sql: &str) -> Result<Round> {
    use rusqlite::ffi;
    let db = Connection::open_in_memory()?;
    let text_z = std::ffi::CString::new(sql).expect("no NUL in the script");
    let mut rc = ffi::SQLITE_OK;
    let t = Instant::now();
    // SAFETY: `text_z` and `db` outlive the loop; every statement is finalized.
    unsafe {
        let mut z = text_z.as_ptr();
        while *z != 0 && rc == ffi::SQLITE_OK {
            let mut st = std::ptr::null_mut();
            rc = ffi::sqlite3_prepare_v2(db.handle(), z, -1, &mut st, &mut z);
            if rc == ffi::SQLITE_OK && !st.is_null() {
                while ffi::sqlite3_step(st) == ffi::SQLITE_ROW {}
                rc = ffi::sqlite3_finalize(st);
            }
        }
    }
    let d = t.elapsed();
    Ok((
        format!(
            "rc {rc}, {}",
            text(&db, "SELECT count(*) || ' rows' FROM t")
        ),
        d,
    ))
}

/// N executions of one INSERT with 30 parameters, bound by name or by position.
fn bind(n: usize, named: bool) -> Result<Round> {
    let db = Connection::open_in_memory()?;
    let names: Vec<String> = (1..=30).map(|i| format!(":field{i:02}")).collect();
    let cols: Vec<String> = (1..=30).map(|i| format!("field{i:02}")).collect();
    db.execute_batch(&format!("CREATE TABLE t({}); BEGIN", cols.join(",")))?;
    let mut st = db.prepare(&format!("INSERT INTO t VALUES({})", names.join(",")))?;
    let t = Instant::now();
    for i in 0..n as i64 {
        if named {
            let p: Vec<(&str, &dyn ToSql)> = names
                .iter()
                .map(|n| (n.as_str(), &i as &dyn ToSql))
                .collect();
            st.execute(p.as_slice())?;
        } else {
            let p: Vec<&dyn ToSql> = names.iter().map(|_| &i as &dyn ToSql).collect();
            st.execute(p.as_slice())?;
        }
    }
    let d = t.elapsed();
    drop(st);
    db.execute_batch("COMMIT")?;
    Ok((
        text(
            &db,
            "SELECT count(*) || ' rows, sums ' || sum(field01) || ' ' || sum(field30) FROM t",
        ),
        d,
    ))
}

/// N executions of an INSERT while 300 other statements are prepared, with or
/// without an interrupt handle taken from the connection.
fn execute_with_statements(n: usize, handle: bool) -> Result<Round> {
    let db = Connection::open_in_memory()?;
    db.execute_batch("CREATE TABLE t(a); BEGIN")?;
    let h = handle.then(|| db.get_interrupt_handle());
    let mut kept = Vec::new();
    for i in 0..300 {
        kept.push(db.prepare(&format!("SELECT a+{i} FROM t"))?);
    }
    let mut st = db.prepare("INSERT INTO t VALUES(?1)")?;
    let t = Instant::now();
    for i in 0..n as i64 {
        st.execute([i])?;
    }
    let d = t.elapsed();
    drop(st);
    drop(kept);
    drop(h);
    Ok((
        text(&db, "SELECT count(*) || ' rows, sum ' || sum(a) FROM t"),
        d,
    ))
}

/// N times `prepare_cached` of the same SELECT by key, of 40 columns or of one.
fn prepare_cached(n: usize, wide: bool) -> Result<Round> {
    let db = Connection::open_in_memory()?;
    let cols: Vec<String> = (1..=40).map(|i| format!("column_{i:02} INTEGER")).collect();
    db.execute_batch(&format!(
        "CREATE TABLE t(id INTEGER PRIMARY KEY, {})",
        cols.join(",")
    ))?;
    db.execute_batch("INSERT INTO t(id) VALUES(1),(2),(3),(4)")?;
    let sql = if wide {
        "SELECT * FROM t WHERE id=?1"
    } else {
        "SELECT id FROM t WHERE id=?1"
    };
    let mut sum = 0i64;
    let t = Instant::now();
    for i in 0..n as i64 {
        let mut st = db.prepare_cached(sql)?;
        sum += st.query_row([i % 4 + 1], |r| r.get::<_, i64>(0))?;
    }
    let d = t.elapsed();
    Ok((format!("sum {}", black_box(sum)), d))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let case = args[1].as_str();
    let number = |i: usize| args[i].parse::<usize>().expect("a number");
    let (n, rounds, budget) = (number(2), number(3), Duration::from_secs(number(4) as u64));
    let script = match case {
        "batch_tail" | "batch_c_loop" => short_statements(n),
        "batch_script_20mb" => long_statements(n),
        _ => String::new(),
    };
    let start = Instant::now();
    let mut result: Option<String> = None;
    let mut best = Duration::MAX;
    let mut done = 0;
    while done < rounds && (done == 0 || start.elapsed() < budget) {
        let r = match case {
            "version" => version(),
            "batch_tail" | "batch_script_20mb" => batch(&script),
            #[cfg(feature = "original")]
            "batch_c_loop" => batch_c_loop(&script),
            "named_bind" => bind(n, true),
            "named_bind_control_positional" => bind(n, false),
            "interrupt_handle" => execute_with_statements(n, true),
            "interrupt_handle_control_none" => execute_with_statements(n, false),
            "prepare_cached_wide" => prepare_cached(n, true),
            "prepare_cached_control_one_column" => prepare_cached(n, false),
            _ => panic!("no such case: {case}"),
        };
        let (text, d) = r.unwrap_or_else(|e| (err(&e), Duration::ZERO));
        done += 1;
        best = best.min(d);
        match &result {
            None => result = Some(text),
            Some(first) if *first != text => {
                result = Some(format!("rounds differ: {first} || {text}"));
                break;
            }
            Some(_) => {}
        }
    }
    println!(
        "{}\t{}\t{done}",
        result.unwrap_or_default(),
        best.as_micros()
    );
}
