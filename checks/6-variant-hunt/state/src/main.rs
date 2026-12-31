//! The same steps on the original SQLite (C API, making the calls rusqlite
//! makes) and on ox-rusqlite / ox-sqlite.
use std::error::Error as _;
use std::ffi::{CStr, CString};
use std::io::Write;
use std::os::raw::{c_char, c_int, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::Duration;

use ox_rusqlite::backup::Backup;
use ox_rusqlite::{Connection, OpenFlags};
use ox_sqlite::{DbStatus, DeserializeFlags, Library, Limit, SerializeFlags};

type Db = *mut c_void;

extern "C" {
    fn sqlite3_initialize() -> c_int;
    fn sqlite3_open_v2(name: *const c_char, db: *mut Db, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close_v2(db: Db) -> c_int;
    fn sqlite3_extended_result_codes(db: Db, on: c_int) -> c_int;
    fn sqlite3_busy_timeout(db: Db, ms: c_int) -> c_int;
    fn sqlite3_exec(db: Db, sql: *const c_char, cb: *const c_void, arg: *mut c_void, err: *mut *mut c_char) -> c_int;
    fn sqlite3_prepare_v2(db: Db, sql: *const c_char, n: c_int, st: *mut *mut c_void, tail: *mut *const c_char) -> c_int;
    fn sqlite3_step(st: *mut c_void) -> c_int;
    fn sqlite3_finalize(st: *mut c_void) -> c_int;
    fn sqlite3_column_count(st: *mut c_void) -> c_int;
    fn sqlite3_column_text(st: *mut c_void, i: c_int) -> *const c_char;
    fn sqlite3_hard_heap_limit64(n: i64) -> i64;
    fn sqlite3_soft_heap_limit64(n: i64) -> i64;
    fn sqlite3_memory_used() -> i64;
    fn sqlite3_memory_highwater(reset: c_int) -> i64;
    fn sqlite3_db_status(db: Db, op: c_int, cur: *mut c_int, hi: *mut c_int, reset: c_int) -> c_int;
    fn sqlite3_limit(db: Db, id: c_int, v: c_int) -> c_int;
    fn sqlite3_backup_init(to: Db, to_name: *const c_char, from: Db, from_name: *const c_char) -> *mut c_void;
    fn sqlite3_backup_step(b: *mut c_void, n: c_int) -> c_int;
    fn sqlite3_backup_finish(b: *mut c_void) -> c_int;
    fn sqlite3_serialize(db: Db, schema: *const c_char, size: *mut i64, flags: u32) -> *mut u8;
    fn sqlite3_deserialize(db: Db, schema: *const c_char, data: *mut u8, sz: i64, buf: i64, flags: u32) -> c_int;
    fn sqlite3_free(p: *mut c_void);
}

const READONLY: c_int = 0x1;
const READWRITE: c_int = 0x2;
const CREATE: c_int = 0x4;
const URI: c_int = 0x40;
const NOMUTEX: c_int = 0x8000;
const RW: c_int = READWRITE | CREATE | URI | NOMUTEX;

// ---- the original, as rusqlite uses it

struct C(Db);
// (one thread uses it at a time)
unsafe impl Send for C {}

impl C {
    fn open_flags(path: &str, flags: c_int) -> C {
        let p = CString::new(path).unwrap();
        let mut db: Db = ptr::null_mut();
        let rc = unsafe { sqlite3_open_v2(p.as_ptr(), &mut db, flags, ptr::null()) };
        assert_eq!(rc, 0, "original: open {path}");
        unsafe {
            sqlite3_extended_result_codes(db, 1);
            // rusqlite's default
            sqlite3_busy_timeout(db, 5000);
        }
        C(db)
    }
    fn open(path: &str) -> C {
        C::open_flags(path, RW)
    }
    /// `sqlite3_open`, as `Library::sqlite3_open` does it: with NOMUTEX the
    /// connection has no mutex to allocate, and the memory counts differ.
    fn open_plain(path: &str) -> C {
        let p = CString::new(path).unwrap();
        let mut db: Db = ptr::null_mut();
        let rc = unsafe { sqlite3_open_v2(p.as_ptr(), &mut db, READWRITE | CREATE, ptr::null()) };
        assert_eq!(rc, 0, "original: open {path}");
        C(db)
    }
    fn exec(&self, sql: &str) -> String {
        let s = CString::new(sql).unwrap();
        let rc = unsafe { sqlite3_exec(self.0, s.as_ptr(), ptr::null(), ptr::null_mut(), ptr::null_mut()) };
        if rc == 0 { "ok".to_string() } else { format!("err {}", rc & 0xff) }
    }
    fn q(&self, sql: &str) -> String {
        let s = CString::new(sql).unwrap();
        let mut st: *mut c_void = ptr::null_mut();
        let rc = unsafe { sqlite3_prepare_v2(self.0, s.as_ptr(), -1, &mut st, ptr::null_mut()) };
        if rc != 0 {
            return format!("err {}", rc & 0xff);
        }
        let mut rows: Vec<String> = Vec::new();
        let last;
        loop {
            let rc = unsafe { sqlite3_step(st) };
            if rc != 100 {
                last = rc;
                break;
            }
            let n = unsafe { sqlite3_column_count(st) };
            let mut cols: Vec<String> = Vec::new();
            for i in 0..n {
                let p = unsafe { sqlite3_column_text(st, i) };
                cols.push(if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() });
            }
            rows.push(cols.join("|"));
        }
        unsafe { sqlite3_finalize(st) };
        if last != 101 { format!("err {}", last & 0xff) } else { rows.join(";") }
    }
}

impl Drop for C {
    fn drop(&mut self) {
        unsafe { sqlite3_close_v2(self.0) };
    }
}

// ---- ox-rusqlite

fn xerr(e: &ox_rusqlite::Error) -> String {
    match e.source().and_then(|s| s.downcast_ref::<ox_rusqlite::ffi::Error>()) {
        Some(f) => format!("err {}", f.extended_code.get() & 0xff),
        None => format!("error {e}"),
    }
}

fn xrows(c: &Connection, sql: &str) -> ox_rusqlite::Result<String> {
    let mut st = c.prepare(sql)?;
    let n = st.column_count();
    let mut rows = st.query([])?;
    let mut out: Vec<String> = Vec::new();
    while let Some(r) = rows.next()? {
        let mut cols: Vec<String> = Vec::new();
        for i in 0..n {
            use ox_rusqlite::types::ValueRef;
            cols.push(match r.get_ref(i)? {
                ValueRef::Null => String::new(),
                ValueRef::Integer(v) => v.to_string(),
                ValueRef::Real(v) => v.to_string(),
                ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
                ValueRef::Blob(b) => format!("blob{}", b.len()),
            });
        }
        out.push(cols.join("|"));
    }
    Ok(out.join(";"))
}

fn xq(c: &Connection, sql: &str) -> String {
    match xrows(c, sql) {
        Ok(s) => s,
        Err(e) => xerr(&e),
    }
}

fn xexec(c: &Connection, sql: &str) -> String {
    match c.execute_batch(sql) {
        Ok(()) => "ok".to_string(),
        Err(e) => xerr(&e),
    }
}

fn xopen(path: &str) -> Connection {
    Connection::open(path).unwrap_or_else(|e| panic!("ox open {path}: {e}"))
}

fn file(dir: &Path, name: &str) -> String {
    dir.join(name).to_str().unwrap().to_string()
}

fn header18(path: &str) -> String {
    std::fs::read(path).ok().and_then(|b| b.get(18).map(|v| v.to_string())).unwrap_or_else(|| "none".into())
}

type Out = Vec<(&'static str, String)>;

// ---- memory accounting and limits, C API against C API (controls)

const WORK: &str = "CREATE TABLE t(a INTEGER PRIMARY KEY, b TEXT, c BLOB); \
CREATE INDEX tb ON t(b); \
WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM r WHERE n<2000) INSERT INTO t SELECT n, printf('%064d', n*7919%2000), zeroblob(n%300) FROM r; \
UPDATE t SET b = b || 'x' WHERE a%3=0; \
DELETE FROM t WHERE a%5=0; \
CREATE TABLE u AS SELECT * FROM t ORDER BY b DESC;";

fn mem_orig(_d: &Path) -> Out {
    let mut o: Out = Vec::new();
    unsafe { sqlite3_initialize() };
    // whatever a first use allocates for good is in the base, on both sides
    C::open_plain(":memory:").exec(WORK);
    let base = unsafe { sqlite3_memory_used() };
    unsafe { sqlite3_memory_highwater(1) };
    let c = C::open_plain(":memory:");
    let rel = || (unsafe { sqlite3_memory_used() } - base).to_string();
    o.push(("after_open", rel()));
    c.exec(WORK);
    o.push(("after_work", rel()));
    o.push(("highwater_after_work", (unsafe { sqlite3_memory_highwater(0) } - base).to_string()));
    for (name, op) in [("dbstatus_cache", 1), ("dbstatus_schema", 2), ("dbstatus_stmt", 3)] {
        let (mut cur, mut hi) = (0, 0);
        unsafe { sqlite3_db_status(c.0, op, &mut cur, &mut hi, 0) };
        o.push((name, cur.to_string()));
    }
    c.exec("VACUUM");
    o.push(("after_vacuum", rel()));
    c.exec("ATTACH ':memory:' AS z; CREATE TABLE z.w AS SELECT * FROM t; DETACH z");
    o.push(("after_attach_detach", rel()));
    let mut l = Vec::new();
    for i in 0..13 {
        let was = unsafe { sqlite3_limit(c.0, i, 2147483647) };
        let max = unsafe { sqlite3_limit(c.0, i, 7) };
        let now = unsafe { sqlite3_limit(c.0, i, -1) };
        l.push(format!("{was}/{max}/{now}"));
    }
    o.push(("limits", l.join(",")));
    o
}

fn mem_ox(_d: &Path) -> Out {
    let mut o: Out = Vec::new();
    let mut l = Library::new();
    let _ = l.sqlite3_initialize();
    let warm = l.sqlite3_open(":memory:").expect("open");
    let _ = l.sqlite3_exec(warm, WORK, None);
    let _ = l.sqlite3_close_v2(warm);
    let base = l.sqlite3_memory_used();
    l.sqlite3_memory_highwater(1);
    let db = l.sqlite3_open(":memory:").expect("open");
    o.push(("after_open", (l.sqlite3_memory_used() - base).to_string()));
    let _ = l.sqlite3_exec(db, WORK, None);
    o.push(("after_work", (l.sqlite3_memory_used() - base).to_string()));
    o.push(("highwater_after_work", (l.sqlite3_memory_highwater(0) - base).to_string()));
    for (name, op) in [("dbstatus_cache", 1), ("dbstatus_schema", 2), ("dbstatus_stmt", 3)] {
        let cur = l.sqlite3_db_status(db, DbStatus(op), 0).map(|v| v.0).unwrap_or(-1);
        o.push((name, cur.to_string()));
    }
    let _ = l.sqlite3_exec(db, "VACUUM", None);
    o.push(("after_vacuum", (l.sqlite3_memory_used() - base).to_string()));
    let _ = l.sqlite3_exec(db, "ATTACH ':memory:' AS z; CREATE TABLE z.w AS SELECT * FROM t; DETACH z", None);
    o.push(("after_attach_detach", (l.sqlite3_memory_used() - base).to_string()));
    let mut v = Vec::new();
    for i in 0..13 {
        let was = l.sqlite3_limit(db, Limit(i), 2147483647);
        let max = l.sqlite3_limit(db, Limit(i), 7);
        let now = l.sqlite3_limit(db, Limit(i), -1);
        v.push(format!("{was}/{max}/{now}"));
    }
    o.push(("limits", v.join(",")));
    let _ = l.sqlite3_close_v2(db);
    o
}

fn hard_orig(_d: &Path) -> Out {
    let mut s = String::new();
    for k in 0..60 {
        let c = C::open_plain(":memory:");
        unsafe { sqlite3_hard_heap_limit64(100_000 + k * 25_000) };
        s.push_str(&c.exec(WORK));
        s.push(',');
        unsafe {
            sqlite3_hard_heap_limit64(0);
            sqlite3_soft_heap_limit64(0);
        }
    }
    vec![("sweep", s)]
}

fn hard_ox(_d: &Path) -> Out {
    let mut s = String::new();
    for k in 0..60 {
        let mut l = Library::new();
        let db = l.sqlite3_open(":memory:").expect("open");
        l.sqlite3_hard_heap_limit64(100_000 + k * 25_000);
        match l.sqlite3_exec(db, WORK, None) {
            Ok(()) => s.push_str("ok"),
            Err(e) => s.push_str(&format!("err {}", e.code & 0xff)),
        }
        s.push(',');
        l.sqlite3_hard_heap_limit64(0);
        l.sqlite3_soft_heap_limit64(0);
        let _ = l.sqlite3_close_v2(db);
    }
    vec![("sweep", s)]
}

// ---- deserialize without FREEONCLOSE, again and again (the caller's buffer)

const IMAGE: &str = "CREATE TABLE t(x); INSERT INTO t VALUES(zeroblob(50000000));";

fn mb100(delta: i64) -> i64 {
    (delta + 50_000_000) / 100_000_000 * 100
}

fn deser_orig(_d: &Path) -> Out {
    let mut image = {
        let c = C::open(":memory:");
        c.exec(IMAGE);
        let main = CString::new("main").unwrap();
        let mut n: i64 = 0;
        let p = unsafe { sqlite3_serialize(c.0, main.as_ptr(), &mut n, 0) };
        assert!(!p.is_null());
        let v = unsafe { std::slice::from_raw_parts(p, n as usize) }.to_vec();
        unsafe { sqlite3_free(p as *mut c_void) };
        v
    };
    let n = image.len() as i64;
    let base = unsafe { sqlite3_memory_used() };
    let mut done = 0;
    let mut last = "ok".to_string();
    {
        let c = C::open(":memory:");
        let main = CString::new("main").unwrap();
        for _ in 0..100 {
            let rc = unsafe { sqlite3_deserialize(c.0, main.as_ptr(), image.as_mut_ptr(), n, n, 0) };
            if rc != 0 {
                last = format!("err {}", rc & 0xff);
                break;
            }
            last = c.exec("SELECT length(x) FROM t");
            if last != "ok" {
                break;
            }
            done += 1;
        }
    }
    let kept = unsafe { sqlite3_memory_used() } - base;
    vec![("rounds", format!("done={done} {last}")), ("memory_used_after_close_mb", mb100(kept).to_string())]
}

fn deser_ox(_d: &Path) -> Out {
    let mut l = Library::new();
    let (mut image, n) = {
        let db = l.sqlite3_open(":memory:").expect("open");
        let _ = l.sqlite3_exec(db, IMAGE, None);
        let (p, n) = l.sqlite3_serialize(db, Some("main"), SerializeFlags(0));
        let p = p.expect("serialize");
        let v = l.alloc_bytes(p, n as usize).to_vec();
        l.sqlite3_free(p);
        let _ = l.sqlite3_close_v2(db);
        (v, n)
    };
    let base = l.sqlite3_memory_used();
    let mut done = 0;
    let mut last = "ok".to_string();
    let db = l.sqlite3_open(":memory:").expect("open");
    for _ in 0..100 {
        if let Err(e) = l.sqlite3_deserialize(db, Some("main"), Some(&mut image[..]), n, DeserializeFlags(0)) {
            last = format!("err {}", e.code & 0xff);
            break;
        }
        if let Err(e) = l.sqlite3_exec(db, "SELECT length(x) FROM t", None) {
            last = format!("err {}", e.code & 0xff);
            break;
        }
        done += 1;
    }
    let _ = l.sqlite3_close_v2(db);
    let kept = l.sqlite3_memory_used() - base;
    vec![("rounds", format!("done={done} {last}")), ("memory_used_after_close_mb", mb100(kept).to_string())]
}

// ---- busy timeout

fn busy_read_orig(_d: &Path) -> Out {
    let c = C::open(":memory:");
    let a = c.q("PRAGMA busy_timeout");
    unsafe { sqlite3_busy_timeout(c.0, 1234) };
    let b = c.q("PRAGMA busy_timeout");
    vec![("default", a), ("after_busy_timeout_1234ms", b)]
}

fn busy_read_ox(_d: &Path) -> Out {
    let c = xopen(":memory:");
    let a = xq(&c, "PRAGMA busy_timeout");
    c.busy_timeout(Duration::from_millis(1234)).expect("busy_timeout");
    let b = xq(&c, "PRAGMA busy_timeout");
    vec![("default", a), ("after_busy_timeout_1234ms", b)]
}

/// A holds the write lock for 300 ms; B wants it.
fn two_writers_orig(d: &Path, mode: &str, pragma: bool) -> String {
    let p = file(d, &format!("w-{mode}-{pragma}.db"));
    let a = C::open(&p);
    a.q(&format!("PRAGMA journal_mode={mode}"));
    a.exec("CREATE TABLE t(x)");
    let b = C::open(&p);
    a.exec("BEGIN IMMEDIATE; INSERT INTO t VALUES(1)");
    let h = std::thread::spawn(move || {
        if pragma {
            b.q("PRAGMA busy_timeout=3000");
        } else {
            unsafe { sqlite3_busy_timeout(b.0, 3000) };
        }
        let r = b.exec("BEGIN IMMEDIATE");
        if r == "ok" {
            b.exec("INSERT INTO t VALUES(2); COMMIT");
        }
        r
    });
    std::thread::sleep(Duration::from_millis(300));
    let commit = a.exec("COMMIT");
    let r = h.join().unwrap();
    format!("second={r} first_commit={commit} rows={}", a.q("SELECT count(*) FROM t"))
}

fn two_writers_ox(d: &Path, mode: &str, pragma: bool) -> String {
    let p = file(d, &format!("w-{mode}-{pragma}.db"));
    let a = xopen(&p);
    xq(&a, &format!("PRAGMA journal_mode={mode}"));
    xexec(&a, "CREATE TABLE t(x)");
    let b = xopen(&p);
    xexec(&a, "BEGIN IMMEDIATE; INSERT INTO t VALUES(1)");
    let h = std::thread::spawn(move || {
        if pragma {
            xq(&b, "PRAGMA busy_timeout=3000");
        } else {
            b.busy_timeout(Duration::from_millis(3000)).expect("busy_timeout");
        }
        let r = xexec(&b, "BEGIN IMMEDIATE");
        if r == "ok" {
            xexec(&b, "INSERT INTO t VALUES(2); COMMIT");
        }
        r
    });
    std::thread::sleep(Duration::from_millis(300));
    let commit = xexec(&a, "COMMIT");
    let r = h.join().unwrap_or_else(|_| "PANIC".into());
    format!("second={r} first_commit={commit} rows={}", xq(&a, "SELECT count(*) FROM t"))
}

fn writers_orig(d: &Path) -> Out {
    vec![
        ("delete_api", two_writers_orig(d, "delete", false)),
        ("delete_pragma", two_writers_orig(d, "delete", true)),
        ("wal_api", two_writers_orig(d, "wal", false)),
        ("wal_pragma", two_writers_orig(d, "wal", true)),
    ]
}

fn writers_ox(d: &Path) -> Out {
    vec![
        ("delete_api", two_writers_ox(d, "delete", false)),
        ("delete_pragma", two_writers_ox(d, "delete", true)),
        ("wal_api", two_writers_ox(d, "wal", false)),
        ("wal_pragma", two_writers_ox(d, "wal", true)),
    ]
}

/// A reader holds its snapshot for 300 ms; B asks for a TRUNCATE checkpoint.
fn ckpt_orig(d: &Path) -> Out {
    let p = file(d, "c.db");
    let a = C::open(&p);
    a.q("PRAGMA journal_mode=wal");
    a.exec("CREATE TABLE t(x); INSERT INTO t VALUES(1)");
    let b = C::open(&p);
    a.exec("BEGIN");
    a.q("SELECT count(*) FROM t");
    b.exec("INSERT INTO t VALUES(2)");
    let h = std::thread::spawn(move || {
        let r = b.q("PRAGMA wal_checkpoint(TRUNCATE)");
        r.split('|').next().unwrap_or("").to_string()
    });
    std::thread::sleep(Duration::from_millis(300));
    a.exec("COMMIT");
    vec![("busy_column", h.join().unwrap())]
}

fn ckpt_ox(d: &Path) -> Out {
    let p = file(d, "c.db");
    let a = xopen(&p);
    xq(&a, "PRAGMA journal_mode=wal");
    xexec(&a, "CREATE TABLE t(x); INSERT INTO t VALUES(1)");
    let b = xopen(&p);
    xexec(&a, "BEGIN");
    xq(&a, "SELECT count(*) FROM t");
    xexec(&b, "INSERT INTO t VALUES(2)");
    let h = std::thread::spawn(move || {
        let r = xq(&b, "PRAGMA wal_checkpoint(TRUNCATE)");
        r.split('|').next().unwrap_or("").to_string()
    });
    std::thread::sleep(Duration::from_millis(300));
    xexec(&a, "COMMIT");
    vec![("busy_column", h.join().unwrap_or_else(|_| "PANIC".into()))]
}

// ---- a read-only connection

const RO_STEPS: [(&str, &str); 4] = [
    ("query_only_readback", "PRAGMA query_only"),
    ("temp_table", "CREATE TEMP TABLE tt(x)"),
    ("temp_rows", "SELECT count(*) FROM temp.sqlite_schema"),
    ("begin_immediate", "BEGIN IMMEDIATE"),
];

fn ro_orig(d: &Path) -> Out {
    let p = file(d, "r.db");
    {
        let c = C::open(&p);
        c.exec("CREATE TABLE t(x); INSERT INTO t VALUES(1),(2),(3)");
    }
    let mut o: Out = Vec::new();
    {
        let c = C::open_flags(&p, READONLY | URI | NOMUTEX);
        for (name, sql) in RO_STEPS {
            o.push((name, c.q(sql)));
        }
        c.exec("ROLLBACK");
        o.push(("journal_mode_wal", c.q("PRAGMA journal_mode=WAL")));
    }
    o.push(("file_header_byte18", header18(&p)));
    o
}

fn ro_ox(d: &Path) -> Out {
    let p = file(d, "r.db");
    {
        let c = xopen(&p);
        xexec(&c, "CREATE TABLE t(x); INSERT INTO t VALUES(1),(2),(3)");
    }
    let mut o: Out = Vec::new();
    {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let c = Connection::open_with_flags(&p, flags).expect("open read-only");
        for (name, sql) in RO_STEPS {
            o.push((name, xq(&c, sql)));
        }
        xexec(&c, "ROLLBACK");
        o.push(("journal_mode_wal", xq(&c, "PRAGMA journal_mode=WAL")));
    }
    o.push(("file_header_byte18", header18(&p)));
    o
}

// ---- the heap limits, process-wide in C

const BIG: &str = "SELECT length(zeroblob(60000000)||x'00')";

fn heap_orig(d: &Path) -> Out {
    let mut o: Out = Vec::new();
    {
        let a = C::open(":memory:");
        let b = C::open(":memory:");
        a.q("PRAGMA hard_heap_limit=50000000");
        o.push(("second_conn_hard", b.q("PRAGMA hard_heap_limit")));
        o.push(("second_conn_soft", b.q("PRAGMA soft_heap_limit")));
        o.push(("second_conn_big_value", b.q(BIG)));
        unsafe {
            sqlite3_hard_heap_limit64(0);
            sqlite3_soft_heap_limit64(0);
        }
    }
    let p = file(d, "h.db");
    {
        let a = C::open(&p);
        a.q("PRAGMA soft_heap_limit=1000000");
    }
    let a = C::open(&p);
    o.push(("after_reopen_soft", a.q("PRAGMA soft_heap_limit")));
    unsafe { sqlite3_soft_heap_limit64(0) };
    o
}

fn heap_ox(d: &Path) -> Out {
    let mut o: Out = Vec::new();
    {
        let a = xopen(":memory:");
        let b = xopen(":memory:");
        xq(&a, "PRAGMA hard_heap_limit=50000000");
        o.push(("second_conn_hard", xq(&b, "PRAGMA hard_heap_limit")));
        o.push(("second_conn_soft", xq(&b, "PRAGMA soft_heap_limit")));
        o.push(("second_conn_big_value", xq(&b, BIG)));
    }
    let p = file(d, "h.db");
    {
        let a = xopen(&p);
        xq(&a, "PRAGMA soft_heap_limit=1000000");
    }
    let a = xopen(&p);
    o.push(("after_reopen_soft", xq(&a, "PRAGMA soft_heap_limit")));
    o
}

// ---- one shared in-memory database under two spellings of its URI

fn shared_orig(_d: &Path) -> Out {
    let a = C::open("file:stm?mode=memory&cache=shared");
    a.exec("CREATE TABLE t(x)");
    let b = C::open("file:stm?cache=shared&mode=memory");
    vec![("other_param_order", b.q("SELECT count(*) FROM t"))]
}

fn shared_ox(_d: &Path) -> Out {
    let a = xopen("file:stm?mode=memory&cache=shared");
    xexec(&a, "CREATE TABLE t(x)");
    let b = xopen("file:stm?cache=shared&mode=memory");
    vec![("other_param_order", xq(&b, "SELECT count(*) FROM t"))]
}

// ---- backup

const ROWS: &str = "CREATE TABLE t(x); INSERT INTO t VALUES(zeroblob(20000)),(zeroblob(20000)),(zeroblob(20000))";

fn step_name(rc: c_int) -> String {
    match rc {
        0 => "More".into(),
        101 => "Done".into(),
        5 => "Busy".into(),
        6 => "Locked".into(),
        other => format!("err {other}"),
    }
}

fn backup_orig(d: &Path) -> Out {
    let mut o: Out = Vec::new();
    let main = CString::new("main").unwrap();
    // the source is written between two steps
    {
        let src = C::open(&file(d, "s1.db"));
        src.exec(ROWS);
        let dst = C::open(&file(d, "d1.db"));
        let b = unsafe { sqlite3_backup_init(dst.0, main.as_ptr(), src.0, main.as_ptr()) };
        assert!(!b.is_null());
        let r1 = step_name(unsafe { sqlite3_backup_step(b, 1) });
        src.exec("INSERT INTO t VALUES(1)");
        let r2 = step_name(unsafe { sqlite3_backup_step(b, -1) });
        unsafe { sqlite3_backup_finish(b) };
        o.push(("written_between_steps", format!("{r1},{r2},rows={}", dst.q("SELECT count(*) FROM t"))));
    }
    // the source connection is in a write transaction, rolled back after
    {
        let src = C::open(&file(d, "s2.db"));
        src.exec(ROWS);
        src.exec("BEGIN; INSERT INTO t VALUES(1)");
        let dst = C::open(&file(d, "d2.db"));
        let b = unsafe { sqlite3_backup_init(dst.0, main.as_ptr(), src.0, main.as_ptr()) };
        assert!(!b.is_null());
        let r = step_name(unsafe { sqlite3_backup_step(b, -1) });
        unsafe { sqlite3_backup_finish(b) };
        src.exec("ROLLBACK");
        o.push(("source_in_write_txn", format!("{r},rows={}", dst.q("SELECT count(*) FROM t"))));
    }
    // a WAL source
    {
        let src = C::open(&file(d, "s3.db"));
        src.q("PRAGMA journal_mode=wal");
        src.exec(ROWS);
        let p = file(d, "d3.db");
        {
            let dst = C::open(&p);
            let b = unsafe { sqlite3_backup_init(dst.0, main.as_ptr(), src.0, main.as_ptr()) };
            assert!(!b.is_null());
            unsafe { sqlite3_backup_step(b, -1) };
            unsafe { sqlite3_backup_finish(b) };
        }
        let h = header18(&p);
        let dst = C::open(&p);
        o.push(("wal_source_copy_journal_mode", dst.q("PRAGMA journal_mode")));
        o.push(("wal_source_copy_header_byte18", h));
    }
    o
}

fn backup_ox(d: &Path) -> Out {
    let mut o: Out = Vec::new();
    {
        let src = xopen(&file(d, "s1.db"));
        xexec(&src, ROWS);
        let mut dst = xopen(&file(d, "d1.db"));
        let r;
        {
            let b = Backup::new(&src, &mut dst).expect("backup");
            let r1 = match b.step(1) {
                Ok(s) => format!("{s:?}"),
                Err(e) => xerr(&e),
            };
            xexec(&src, "INSERT INTO t VALUES(1)");
            let r2 = match b.step(-1) {
                Ok(s) => format!("{s:?}"),
                Err(e) => xerr(&e),
            };
            r = format!("{r1},{r2}");
        }
        o.push(("written_between_steps", format!("{r},rows={}", xq(&dst, "SELECT count(*) FROM t"))));
    }
    {
        let src = xopen(&file(d, "s2.db"));
        xexec(&src, ROWS);
        xexec(&src, "BEGIN; INSERT INTO t VALUES(1)");
        let mut dst = xopen(&file(d, "d2.db"));
        let r = match Backup::new(&src, &mut dst) {
            Ok(b) => match b.step(-1) {
                Ok(s) => format!("{s:?}"),
                Err(e) => xerr(&e),
            },
            Err(e) => format!("init {}", xerr(&e)),
        };
        xexec(&src, "ROLLBACK");
        o.push(("source_in_write_txn", format!("{r},rows={}", xq(&dst, "SELECT count(*) FROM t"))));
    }
    {
        let src = xopen(&file(d, "s3.db"));
        xq(&src, "PRAGMA journal_mode=wal");
        xexec(&src, ROWS);
        let p = file(d, "d3.db");
        {
            let mut dst = xopen(&p);
            let b = Backup::new(&src, &mut dst).expect("backup");
            let _ = b.step(-1);
        }
        let h = header18(&p);
        let dst = xopen(&p);
        o.push(("wal_source_copy_journal_mode", xq(&dst, "PRAGMA journal_mode")));
        o.push(("wal_source_copy_header_byte18", h));
    }
    o
}

// ---- child processes

fn many(side: &str, n: usize) {
    let mut keep_c: Vec<C> = Vec::new();
    let mut keep_x: Vec<Connection> = Vec::new();
    for i in 1..=n {
        let r = if side == "orig" {
            let c = C::open(":memory:");
            let r = c.exec("CREATE TABLE t(x); INSERT INTO t VALUES(1)");
            keep_c.push(c);
            r
        } else {
            match Connection::open_in_memory() {
                Ok(c) => {
                    let r = xexec(&c, "CREATE TABLE t(x); INSERT INTO t VALUES(1)");
                    keep_x.push(c);
                    r
                }
                Err(e) => xerr(&e),
            }
        };
        println!("opened={i} last={r}");
        std::io::stdout().flush().unwrap();
        if r != "ok" {
            break;
        }
    }
}

fn rss_mb() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
        .map_or(0, |kb| kb / 1024)
}

fn rss(side: &str, n: u64) {
    let sql = format!("SELECT length(zeroblob({n})||x'00')");
    let (value, grown) = if side == "orig" {
        let c = C::open(":memory:");
        let before = rss_mb();
        let value = c.q(&sql);
        (value, rss_mb().saturating_sub(before))
    } else {
        let c = xopen(":memory:");
        let before = rss_mb();
        let value = xq(&c, &sql);
        (value, rss_mb().saturating_sub(before))
    };
    eprintln!("resident memory grown, MB: {grown}");
    println!("value={value} kept_400MB_or_more={}", grown >= 400);
}

// ----

type CaseFn = fn(&Path) -> Out;

fn guard(f: CaseFn, dir: &Path) -> Out {
    match catch_unwind(AssertUnwindSafe(|| f(dir))) {
        Ok(o) => o,
        Err(e) => {
            let m = e
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| e.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            vec![("panic", m.replace(['\n', '\t'], " "))]
        }
    }
}

fn cases(work: &Path, tsv: &Path, only: &str) {
    let all: [(&str, CaseFn, CaseFn); 10] = [
        ("memory", mem_orig, mem_ox),
        ("hard_heap_limit", hard_orig, hard_ox),
        ("busy_timeout_readback", busy_read_orig, busy_read_ox),
        ("two_writers", writers_orig, writers_ox),
        ("wal_checkpoint_waits", ckpt_orig, ckpt_ox),
        ("read_only", ro_orig, ro_ox),
        ("heap_limit_scope", heap_orig, heap_ox),
        ("shared_memory_uri", shared_orig, shared_ox),
        ("backup", backup_orig, backup_ox),
        ("deserialize_no_freeonclose", deser_orig, deser_ox),
    ];
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(tsv).unwrap();
    assert!(all.iter().any(|c| c.0 == only), "no case {only}");
    for (name, orig, ox) in all.into_iter().filter(|c| c.0 == only) {
        eprintln!("case {name}");
        let dirs: Vec<PathBuf> = ["a", "b", "c"]
            .iter()
            .map(|s| {
                let d = work.join(name).join(s);
                std::fs::create_dir_all(&d).unwrap();
                d
            })
            .collect();
        let o1 = guard(orig, &dirs[0]);
        let x = guard(ox, &dirs[1]);
        let o2 = guard(orig, &dirs[2]);
        for i in 0..o1.len().max(x.len()) {
            let key = o1.get(i).or(x.get(i)).map_or("?", |v| v.0);
            let a = o1.get(i).map_or("missing", |v| v.1.as_str());
            let a2 = o2.get(i).map_or("missing", |v| v.1.as_str());
            let b = match x.get(i) {
                Some(v) if v.0 == key => v.1.clone(),
                Some(v) => format!("{}: {}", v.0, v.1),
                None => "missing".to_string(),
            };
            let verdict = if a != a2 { "FLAKY" } else if a == b { "SAME" } else { "DIFF" };
            writeln!(f, "{verdict}\t{name}.{key}\t{a}\t{b}").unwrap();
        }
        f.flush().unwrap();
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("cases") => cases(Path::new(&a[2]), Path::new(&a[3]), &a[4]),
        Some("many") => many(&a[2], a[3].parse().unwrap()),
        Some("rss") => rss(&a[2], a[3].parse().unwrap()),
        _ => {
            eprintln!("usage: state-diff cases WORK TSV NAME | many SIDE N | rss SIDE BYTES");
            std::process::exit(2);
        }
    }
}
