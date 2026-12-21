use std::env;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use ox_rusqlite::backup::Backup;
use ox_rusqlite::functions::{Aggregate, Context, FunctionFlags, WindowAggregate};
use ox_rusqlite::hooks::{Action, AuthAction, Authorization};
use ox_rusqlite::serialize::OwnedData;
use ox_rusqlite::session::{ConflictAction, Session};
use ox_rusqlite::types::Value;
use ox_rusqlite::vtab::{array, csvtab, series};
use ox_rusqlite::{params, Connection, ErrorCode, MAIN_DB};

struct ProbeReporter {
    results_dir: PathBuf,
    tsv: String,
    pass: usize,
    fail: usize,
    panic_cnt: usize,
}

impl ProbeReporter {
    fn new(results_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(results_dir.join("findings"));
        Self {
            results_dir,
            tsv: String::from("probe\tverdict\tdetail\n"),
            pass: 0,
            fail: 0,
            panic_cnt: 0,
        }
    }

    fn run<F: FnOnce() -> Result<String, String>>(&mut self, name: &str, f: F) {
        let res = catch_unwind(AssertUnwindSafe(f));
        let (verdict, detail) = match res {
            Ok(Ok(d)) => {
                self.pass += 1;
                ("PASS", d)
            }
            Ok(Err(e)) => {
                self.fail += 1;
                let _ = fs::write(
                    self.results_dir.join("findings").join(format!("rusqlite_{name}_FAIL.log")),
                    format!("probe={name}\nverdict=FAIL\ndetail={e}\n"),
                );
                ("FAIL", e)
            }
            Err(p) => {
                self.panic_cnt += 1;
                let msg = if let Some(s) = p.downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = p.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "non-string panic".to_string()
                };
                let _ = fs::write(
                    self.results_dir.join("findings").join(format!("rusqlite_{name}_PANIC.log")),
                    format!("probe={name}\nverdict=PANIC\npanic={msg}\n"),
                );
                ("PANIC", msg)
            }
        };
        let d1 = detail.replace(['\t', '\n', '\r'], " ");
        self.tsv.push_str(&format!("{name}\t{verdict}\t{d1}\n"));
    }

    fn flush(&self) {
        let _ = fs::write(self.results_dir.join("rusqlite_app.tsv"), &self.tsv);
    }
}

struct SumAgg;
impl Aggregate<i64, i64> for SumAgg {
    fn init(&self, _ctx: &mut Context<'_>) -> ox_rusqlite::Result<i64> {
        Ok(0)
    }
    fn step(&self, ctx: &mut Context<'_>, acc: &mut i64) -> ox_rusqlite::Result<()> {
        *acc += ctx.get::<i64>(0)?;
        Ok(())
    }
    fn finalize(&self, _ctx: &mut Context<'_>, acc: Option<i64>) -> ox_rusqlite::Result<i64> {
        Ok(acc.unwrap_or(0))
    }
}
impl WindowAggregate<i64, i64> for SumAgg {
    fn value(&self, acc: Option<&mut i64>) -> ox_rusqlite::Result<i64> {
        Ok(acc.copied().unwrap_or(0))
    }
    fn inverse(&self, ctx: &mut Context<'_>, acc: &mut i64) -> ox_rusqlite::Result<()> {
        *acc -= ctx.get::<i64>(0)?;
        Ok(())
    }
}

fn probe_wal_pool(work_dir: &Path) -> Result<String, String> {
    let db_path = work_dir.join("pool.db");
    let _ = fs::remove_file(&db_path);
    {
        let c = Connection::open(&db_path).map_err(|e| format!("{e}"))?;
        c.execute_batch(
            "PRAGMA journal_mode=WAL; CREATE TABLE kv(id INTEGER PRIMARY KEY, v INTEGER NOT NULL);",
        )
        .map_err(|e| format!("{e}"))?;
    }
    let committed = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::new();
    for tid in 0..8i64 {
        let p = db_path.clone();
        let cnt = committed.clone();
        handles.push(thread::spawn(move || -> Result<(), String> {
            let mut conn = Connection::open(&p).map_err(|e| format!("{e}"))?;
            conn.busy_timeout(Duration::from_secs(5)).map_err(|e| format!("{e}"))?;
            if tid < 4 {
                for i in 0..25i64 {
                    let id = tid * 100 + i;
                    let mut tx = conn.transaction().map_err(|e| format!("{e}"))?;
                    tx.execute(
                        "INSERT INTO kv(id, v) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET v = v + excluded.v",
                        params![id, i + 1],
                    )
                    .map_err(|e| format!("{e}"))?;
                    {
                        let mut sp = tx.savepoint().map_err(|e| format!("{e}"))?;
                        sp.execute("INSERT INTO kv(id, v) VALUES (?1, -1)", params![id + 10000])
                            .map_err(|e| format!("{e}"))?;
                        sp.rollback().map_err(|e| format!("{e}"))?;
                        sp.finish().map_err(|e| format!("{e}"))?;
                    }
                    tx.commit().map_err(|e| format!("{e}"))?;
                    cnt.fetch_add(1, Ordering::Relaxed);
                }
            } else {
                for _ in 0..40 {
                    let _n: i64 = conn
                        .query_row("SELECT count(*) FROM kv", [], |r| r.get(0))
                        .map_err(|e| format!("{e}"))?;
                }
            }
            Ok(())
        }));
    }
    for h in handles {
        h.join().map_err(|_| "thread panicked".to_string())??;
    }
    let c = Connection::open(&db_path).map_err(|e| format!("{e}"))?;
    let ic: String = c
        .query_row("PRAGMA integrity_check;", [], |r| r.get(0))
        .map_err(|e| format!("{e}"))?;
    let n: i64 = c
        .query_row("SELECT count(*) FROM kv", [], |r| r.get(0))
        .map_err(|e| format!("{e}"))?;
    let exp = committed.load(Ordering::Relaxed) as i64;
    if ic != "ok" || n != exp {
        return Err(format!("ic={ic} count={n} expected={exp}"));
    }
    let _ = fs::remove_file(&db_path);
    Ok(format!("ic=ok rows={n}"))
}

fn probe_interrupt() -> Result<String, String> {
    let conn = Connection::open_in_memory().map_err(|e| format!("{e}"))?;
    let ih = conn.get_interrupt_handle();
    let done = Arc::new(AtomicBool::new(false));
    let done_bg = done.clone();
    let killer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        if !done_bg.load(Ordering::Relaxed) {
            ih.interrupt();
        }
    });
    let res: ox_rusqlite::Result<i64> = conn.query_row(
        "WITH RECURSIVE r(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM r WHERE x < 50000000) SELECT sum(x) FROM r",
        [],
        |r| r.get(0),
    );
    done.store(true, Ordering::Relaxed);
    let _ = killer.join();
    match res {
        Err(ox_rusqlite::Error::SqliteFailure(e, _)) if e.code == ErrorCode::OperationInterrupted => {
            Ok("SQLITE_INTERRUPT".to_string())
        }
        Ok(v) => Err(format!("expected interrupt, got Ok({v})")),
        Err(e) => Err(format!("expected SQLITE_INTERRUPT, got {e:?}")),
    }
}

fn probe_prepare_cached_churn() -> Result<String, String> {
    let conn = Connection::open_in_memory().map_err(|e| format!("{e}"))?;
    conn.execute_batch("CREATE TABLE t(a INT); INSERT INTO t VALUES (1),(2);")
        .map_err(|e| format!("{e}"))?;
    let v1: i64 = {
        let mut s = conn.prepare_cached("SELECT count(*) FROM t").map_err(|e| format!("{e}"))?;
        s.query_row([], |r| r.get(0)).map_err(|e| format!("{e}"))?
    };
    conn.execute_batch("ALTER TABLE t ADD COLUMN b TEXT DEFAULT 'x'; CREATE INDEX idx_b ON t(b); VACUUM; DROP INDEX idx_b;")
        .map_err(|e| format!("{e}"))?;
    let v2: i64 = {
        let mut s = conn.prepare_cached("SELECT count(*) FROM t").map_err(|e| format!("{e}"))?;
        s.query_row([], |r| r.get(0)).map_err(|e| format!("{e}"))?
    };
    if v1 != 2 || v2 != 2 {
        return Err(format!("v1={v1} v2={v2}"));
    }
    Ok("v1=2 v2=2".to_string())
}

fn probe_type_conversions() -> Result<String, String> {
    let conn = Connection::open_in_memory().map_err(|e| format!("{e}"))?;
    conn.execute_batch(
        "CREATE TABLE ty(dt TEXT, utc TEXT, u BLOB, j TEXT, url TEXT, i128b BLOB, jf TEXT, tm TEXT, n TEXT);",
    )
    .map_err(|e| format!("{e}"))?;
    let ndt = chrono::NaiveDate::from_ymd_opt(2026, 12, 21)
        .unwrap()
        .and_hms_opt(12, 34, 56)
        .unwrap();
    let utc = chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(ndt, chrono::Utc);
    let uid = uuid::Uuid::from_u128(0x01234567_89ab_cdef_0123_456789abcdef);
    let js = serde_json::json!({"ok": true, "arr": [1, 2, "é"]});
    let u = url::Url::parse("https://example.org/a?b=1").map_err(|e| format!("{e}"))?;
    let big_i: i128 = 123_456_789_012_345_678_901_234_567_890i128;
    let jf = jiff::Timestamp::from_second(1_700_000_000).map_err(|e| format!("{e}"))?;
    let tm = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).map_err(|e| format!("{e}"))?;
    conn.execute(
        "INSERT INTO ty VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![ndt, utc, uid, js, u, big_i, jf, tm, Option::<String>::None],
    )
    .map_err(|e| format!("{e}"))?;
    let ok = conn
        .query_row("SELECT dt,utc,u,j,url,i128b,jf,tm,n FROM ty", [], |r| {
            let r_ndt: chrono::NaiveDateTime = r.get(0)?;
            let r_utc: chrono::DateTime<chrono::Utc> = r.get(1)?;
            let r_uid: uuid::Uuid = r.get(2)?;
            let r_js: serde_json::Value = r.get(3)?;
            let r_u: url::Url = r.get(4)?;
            let r_big: i128 = r.get(5)?;
            let r_jf: jiff::Timestamp = r.get(6)?;
            let r_tm: time::OffsetDateTime = r.get(7)?;
            let r_n: Option<String> = r.get(8)?;
            Ok(r_ndt == ndt && r_utc == utc && r_uid == uid && r_js == js && r_u == u && r_big == big_i && r_jf == jf && r_tm == tm && r_n.is_none())
        })
        .map_err(|e| format!("{e}"))?;
    if ok {
        Ok("all 9 round-trips matched".to_string())
    } else {
        Err("round-trip mismatch".to_string())
    }
}

fn probe_vtabs(work_dir: &Path) -> Result<String, String> {
    let conn = Connection::open_in_memory().map_err(|e| format!("{e}"))?;
    series::load_module(&conn).map_err(|e| format!("{e}"))?;
    array::load_module(&conn).map_err(|e| format!("{e}"))?;
    csvtab::load_module(&conn).map_err(|e| format!("{e}"))?;
    let s_sum: i64 = conn
        .query_row("SELECT sum(value) FROM generate_series(1, 10)", [], |r| r.get(0))
        .map_err(|e| format!("{e}"))?;
    let arr = Rc::new(vec![Value::from(10i64), Value::from(20i64), Value::from(30i64)]);
    let a_sum: i64 = conn
        .query_row("SELECT sum(value) FROM rarray(?1)", [arr], |r| r.get(0))
        .map_err(|e| format!("{e}"))?;
    let csv_p = work_dir.join("sample.csv");
    fs::write(&csv_p, "k,v\na,1\nb,2\nc,3\n").map_err(|e| format!("{e}"))?;
    conn.execute_batch(&format!(
        "CREATE VIRTUAL TABLE c USING csv(filename='{}', header=yes);",
        csv_p.to_string_lossy()
    ))
    .map_err(|e| format!("{e}"))?;
    let c_cnt: i64 = conn
        .query_row("SELECT count(*) FROM c", [], |r| r.get(0))
        .map_err(|e| format!("{e}"))?;
    let _ = fs::remove_file(&csv_p);
    if s_sum == 55 && a_sum == 60 && c_cnt == 3 {
        Ok("series=55 array=60 csv=3".to_string())
    } else {
        Err(format!("series={s_sum} array={a_sum} csv={c_cnt}"))
    }
}

fn probe_callbacks_blob_backup_session() -> Result<String, String> {
    let mut conn = Connection::open_in_memory().map_err(|e| format!("{e}"))?;
    conn.create_scalar_function("dbl", 1, FunctionFlags::SQLITE_UTF8, |ctx| {
        Ok(ctx.get::<i64>(0)? * 2)
    })
    .map_err(|e| format!("{e}"))?;
    conn.create_aggregate_function("mysum", 1, FunctionFlags::SQLITE_UTF8, SumAgg)
        .map_err(|e| format!("{e}"))?;
    conn.create_window_function("mwsum", 1, FunctionFlags::SQLITE_UTF8, SumAgg)
        .map_err(|e| format!("{e}"))?;
    conn.create_collation("REV", |a, b| b.cmp(a)).map_err(|e| format!("{e}"))?;

    let upd = Arc::new(AtomicUsize::new(0));
    let upd_c = upd.clone();
    conn.update_hook(Some(move |_a: Action, _db: &str, _tbl: &str, _r: i64| {
        upd_c.fetch_add(1, Ordering::Relaxed);
    }))
    .map_err(|e| format!("{e}"))?;
    let pre = Arc::new(AtomicUsize::new(0));
    let pre_c = pre.clone();
    conn.preupdate_hook(Some(move |_a: Action, _db: &str, _tbl: &str, _case: &_| {
        pre_c.fetch_add(1, Ordering::Relaxed);
    }))
    .map_err(|e| format!("{e}"))?;
    let rb = Arc::new(AtomicUsize::new(0));
    let rb_c = rb.clone();
    conn.rollback_hook(Some(move || {
        rb_c.fetch_add(1, Ordering::Relaxed);
    }))
    .map_err(|e| format!("{e}"))?;
    let veto = Arc::new(AtomicBool::new(false));
    let veto_c = veto.clone();
    conn.commit_hook(Some(move || veto_c.load(Ordering::Relaxed)))
        .map_err(|e| format!("{e}"))?;

    conn.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, k TEXT, v INT, b BLOB);")
        .map_err(|e| format!("{e}"))?;
    conn.execute("INSERT INTO t VALUES (100,'pre',1,NULL)", [])
        .map_err(|e| format!("{e}"))?;
    conn.execute("DELETE FROM t WHERE id=100", [])
        .map_err(|e| format!("{e}"))?;
    let pre_cnt = pre.load(Ordering::Relaxed);
    if pre_cnt < 2 {
        return Err(format!("expected preupdate_hook count >= 2, got {pre_cnt}"));
    }
    let cs = {
        let mut sess = Session::new(&conn).map_err(|e| format!("{e}"))?;
        sess.attach(Some("t")).map_err(|e| format!("{e}"))?;
        conn.execute("INSERT INTO t VALUES (1,'a',10,zeroblob(16))", [])
            .map_err(|e| format!("{e}"))?;
        conn.execute("INSERT INTO t VALUES (2,'b',20,zeroblob(16))", [])
            .map_err(|e| format!("{e}"))?;
        sess.changeset().map_err(|e| format!("{e}"))?
    };
    let inv = cs.invert().map_err(|e| format!("{e}"))?;

    // Blob I/O
    {
        let mut blob = conn.blob_open(MAIN_DB, "t", "b", 1, false).map_err(|e| format!("{e}"))?;
        blob.write_at(b"ABCD", 4).map_err(|e| format!("{e}"))?;
        let mut out = [0u8; 4];
        blob.read_at(&mut out, 4).map_err(|e| format!("{e}"))?;
        if &out != b"ABCD" {
            return Err(format!("blob mismatch: {out:?}"));
        }
    }

    // Authorizer
    conn.authorizer(Some(|ctx: ox_rusqlite::hooks::AuthContext<'_>| match ctx.action {
        AuthAction::Delete { .. } => Authorization::Deny,
        _ => Authorization::Allow,
    }))
    .map_err(|e| format!("{e}"))?;
    let del_denied = conn.execute("DELETE FROM t WHERE id=1", []).is_err();
    conn.authorizer(None::<fn(ox_rusqlite::hooks::AuthContext<'_>) -> Authorization>).map_err(|e| format!("{e}"))?;
    if !del_denied {
        return Err("authorizer failed to deny DELETE".to_string());
    }

    // Commit hook veto
    veto.store(true, Ordering::Relaxed);
    let _ = conn.execute_batch("BEGIN; INSERT INTO t VALUES (9,'z',9,NULL); COMMIT;");
    veto.store(false, Ordering::Relaxed);

    // UDF + Agg + Window + Collation
    let v: i64 = conn
        .query_row("SELECT dbl(mysum(v)) FROM t", [], |r| r.get(0))
        .map_err(|e| format!("{e}"))?;
    let w: i64 = conn
        .query_row("SELECT mwsum(v) OVER (ORDER BY id ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM t ORDER BY id COLLATE REV LIMIT 1", [], |r| r.get(0))
        .map_err(|e| format!("{e}"))?;

    // Backup + serialize + session apply
    let mut dst = Connection::open_in_memory().map_err(|e| format!("{e}"))?;
    {
        let bk = Backup::new(&conn, &mut dst).map_err(|e| format!("{e}"))?;
        bk.run_to_completion(5, Duration::ZERO, None).map_err(|e| format!("{e}"))?;
    }
    let ser = conn.serialize(MAIN_DB).map_err(|e| format!("{e}"))?;
    let ser_vec = ser.to_vec();
    let mut dst2 = Connection::open_in_memory().map_err(|e| format!("{e}"))?;
    dst2.deserialize(MAIN_DB, OwnedData::from_vec(ser_vec), true).map_err(|e| format!("{e}"))?;
    let dst2_cnt: i64 = dst2.query_row("SELECT count(*) FROM t", [], |r| r.get(0)).map_err(|e| format!("{e}"))?;

    // Apply inverted changeset to fresh copy
    let empty_cs = Connection::open_in_memory().map_err(|e| format!("{e}"))?;
    empty_cs.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, k TEXT, v INT, b BLOB);").map_err(|e| format!("{e}"))?;
    empty_cs.apply(&cs, None::<fn(&str) -> bool>, |_, _| ConflictAction::SQLITE_CHANGESET_REPLACE).map_err(|e| format!("{e}"))?;
    let applied_cnt: i64 = empty_cs.query_row("SELECT count(*) FROM t", [], |r| r.get(0)).map_err(|e| format!("{e}"))?;
    empty_cs.apply(&inv, None::<fn(&str) -> bool>, |_, _| ConflictAction::SQLITE_CHANGESET_REPLACE).map_err(|e| format!("{e}"))?;
    let reverted_cnt: i64 = empty_cs.query_row("SELECT count(*) FROM t", [], |r| r.get(0)).map_err(|e| format!("{e}"))?;

    Ok(format!(
        "v={v} w={w} upd={} pre={} rb={} dst2={dst2_cnt} app={applied_cnt} rev={reverted_cnt}",
        upd.load(Ordering::Relaxed),
        pre.load(Ordering::Relaxed),
        rb.load(Ordering::Relaxed)
    ))
}

fn probe_large_blob_and_deser() -> Result<String, String> {
    let conn = Connection::open_in_memory().map_err(|e| format!("{e}"))?;
    conn.execute_batch("CREATE TABLE b(x BLOB);").map_err(|e| format!("{e}"))?;
    let big = vec![0u8; 60_000_000];
    let r = catch_unwind(AssertUnwindSafe(|| conn.execute("INSERT INTO b VALUES (?1)", [&big])));
    match r {
        Ok(Ok(_)) => Ok("insert_60mb=OK".to_string()),
        Ok(Err(e)) => Ok(format!("insert_60mb=ERR({e})")),
        Err(_) => Err("insert_60mb=PANIC".to_string()),
    }
}

fn probe_deserialize_60mb() -> Result<String, String> {
    let mut src = Connection::open_in_memory().map_err(|e| format!("{e}"))?;
    src.execute_batch("CREATE TABLE s(x INT); INSERT INTO s VALUES (1);")
        .map_err(|e| format!("{e}"))?;
    let ser = src.serialize(MAIN_DB).map_err(|e| format!("{e}"))?;
    let ser_vec = ser.to_vec();
    let mut big = vec![0u8; 60 * 1024 * 1024];
    big[..ser_vec.len()].copy_from_slice(&ser_vec);
    let mut conn = Connection::open_in_memory().map_err(|e| format!("{e}"))?;
    let r = catch_unwind(AssertUnwindSafe(|| {
        conn.deserialize(MAIN_DB, OwnedData::from_vec(big), true)
    }));
    match r {
        Ok(Ok(())) => Ok("deser_60mb=OK".to_string()),
        Ok(Err(e)) => Ok(format!("deser_60mb=ERR({e})")),
        Err(_) => Err("deser_60mb=PANIC".to_string()),
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut work_dir = None;
    let mut results_dir = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--work-dir" => { i += 1; work_dir = args.get(i).map(PathBuf::from); }
            "--results-dir" => { i += 1; results_dir = args.get(i).map(PathBuf::from); }
            other => { eprintln!("unknown arg: {other}"); std::process::exit(2); }
        }
        i += 1;
    }
    let work_dir = work_dir.expect("--work-dir required");
    let results_dir = results_dir.expect("--results-dir required");
    fs::create_dir_all(&work_dir).unwrap();
    fs::create_dir_all(&results_dir).unwrap();
    let _ = Mutex::new(());

    let mut rep = ProbeReporter::new(results_dir);
    let wd1 = work_dir.clone();
    rep.run("wal_pool_8threads", || probe_wal_pool(&wd1));
    rep.run("interrupt_cross_thread", probe_interrupt);
    rep.run("prepare_cached_schema_churn", probe_prepare_cached_churn);
    rep.run("type_conversions_full", probe_type_conversions);
    let wd2 = work_dir.clone();
    rep.run("vtab_series_array_csv", || probe_vtabs(&wd2));
    rep.run("callbacks_blob_backup_session", probe_callbacks_blob_backup_session);
    rep.run("large_blob_60mb_insert", probe_large_blob_and_deser);
    rep.run("deserialize_60mb_readonly", probe_deserialize_60mb);
    rep.flush();
    println!("rusqlite-app: pass={} fail={} panic={}", rep.pass, rep.fail, rep.panic_cnt);
}
