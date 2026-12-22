//! What one instance per connection costs in a deployment, C against ox-rusqlite.
//! Usage: env-probe <orig|ox> <scenario> [args]. The last stdout line is
//! "RESULT <status>\t<metrics>"; a process that aborts prints none.
use std::ffi::{CStr, CString};
use std::io::Write;
use std::os::raw::{c_char, c_int};
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::Instant;

#[cfg(feature = "jemalloc")]
#[global_allocator]
static ALLOC: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

#[cfg(feature = "mimalloc")]
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// A byte-counting allocator as programs write it: `alloc` and `dealloc`
/// only, so `alloc_zeroed` is the trait's default.
#[cfg(feature = "counting")]
mod counting {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NOW: AtomicUsize = AtomicUsize::new(0);

    struct Counting;

    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            let p = System.alloc(l);
            if !p.is_null() {
                NOW.fetch_add(l.size(), Ordering::Relaxed);
            }
            p
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            System.dealloc(p, l);
            NOW.fetch_sub(l.size(), Ordering::Relaxed);
        }
    }

    #[global_allocator]
    static A: Counting = Counting;
}

#[repr(C)]
struct RawDb {
    _p: [u8; 0],
}
#[repr(C)]
struct RawStmt {
    _p: [u8; 0],
}

extern "C" {
    fn sqlite3_open_v2(f: *const c_char, db: *mut *mut RawDb, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close(db: *mut RawDb) -> c_int;
    fn sqlite3_prepare_v2(db: *mut RawDb, sql: *const c_char, n: c_int, stmt: *mut *mut RawStmt, tail: *mut *const c_char) -> c_int;
    fn sqlite3_step(stmt: *mut RawStmt) -> c_int;
    fn sqlite3_finalize(stmt: *mut RawStmt) -> c_int;
    fn sqlite3_column_int64(stmt: *mut RawStmt, col: c_int) -> i64;
    fn sqlite3_errmsg(db: *mut RawDb) -> *const c_char;
    fn sqlite3_errstr(rc: c_int) -> *const c_char;
}

trait Db: Sized + Send + 'static {
    fn open(path: &str) -> Result<Self, String>;
    fn exec(&self, sql: &str) -> Result<(), String>;
    fn int(&self, sql: &str) -> Result<i64, String>;
}

struct Orig(*mut RawDb);
unsafe impl Send for Orig {}

impl Orig {
    fn msg(&self) -> String {
        unsafe { CStr::from_ptr(sqlite3_errmsg(self.0)).to_string_lossy().into_owned() }
    }

    /// Runs every statement of `sql`; the first column of the first row seen.
    fn run(&self, sql: &str) -> Result<Option<i64>, String> {
        let c = CString::new(sql).map_err(|e| e.to_string())?;
        let mut at = c.as_ptr();
        let mut first = None;
        loop {
            let mut stmt: *mut RawStmt = std::ptr::null_mut();
            let mut tail: *const c_char = std::ptr::null();
            let rc = unsafe { sqlite3_prepare_v2(self.0, at, -1, &mut stmt, &mut tail) };
            if rc != 0 {
                return Err(self.msg());
            }
            if stmt.is_null() {
                return Ok(first);
            }
            loop {
                match unsafe { sqlite3_step(stmt) } {
                    100 => {
                        if first.is_none() {
                            first = Some(unsafe { sqlite3_column_int64(stmt, 0) });
                        }
                    }
                    101 => break,
                    _ => {
                        let m = self.msg();
                        unsafe { sqlite3_finalize(stmt) };
                        return Err(m);
                    }
                }
            }
            unsafe { sqlite3_finalize(stmt) };
            at = tail;
        }
    }
}

impl Db for Orig {
    fn open(path: &str) -> Result<Self, String> {
        let c = CString::new(path).map_err(|e| e.to_string())?;
        let mut db: *mut RawDb = std::ptr::null_mut();
        // READWRITE | CREATE | URI | NOMUTEX: rusqlite's defaults
        let rc = unsafe { sqlite3_open_v2(c.as_ptr(), &mut db, 0x2 | 0x4 | 0x40 | 0x8000, std::ptr::null()) };
        if rc != 0 {
            let m = unsafe { CStr::from_ptr(sqlite3_errstr(rc)).to_string_lossy().into_owned() };
            unsafe { sqlite3_close(db) };
            return Err(m);
        }
        Ok(Orig(db))
    }
    fn exec(&self, sql: &str) -> Result<(), String> {
        self.run(sql).map(|_| ())
    }
    fn int(&self, sql: &str) -> Result<i64, String> {
        self.run(sql)?.ok_or_else(|| "no row".to_string())
    }
}

impl Drop for Orig {
    fn drop(&mut self) {
        unsafe { sqlite3_close(self.0) };
    }
}

struct Ox(ox_rusqlite::Connection);

/// The library's message alone (Display of an error without one would make
/// another instance to describe its code).
fn ox_msg(e: ox_rusqlite::Error) -> String {
    match e {
        ox_rusqlite::Error::SqliteFailure(_, Some(m)) => m,
        other => format!("{other:?}"),
    }
}

impl Db for Ox {
    fn open(path: &str) -> Result<Self, String> {
        let c = if path == ":memory:" {
            ox_rusqlite::Connection::open_in_memory()
        } else {
            ox_rusqlite::Connection::open(path)
        };
        c.map(Ox).map_err(ox_msg)
    }
    fn exec(&self, sql: &str) -> Result<(), String> {
        self.0.execute_batch(sql).map_err(ox_msg)
    }
    fn int(&self, sql: &str) -> Result<i64, String> {
        self.0.query_row(sql, (), |r| r.get::<_, i64>(0)).map_err(ox_msg)
    }
}

fn proc_kb(file: &str, key: &str) -> i64 {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix(':')?.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

fn committed_kb() -> i64 {
    proc_kb("/proc/meminfo", "Committed_AS")
}

/// The largest private writable mapping, in MiB.
fn largest_vma_mb() -> u64 {
    std::fs::read_to_string("/proc/self/maps")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let (range, perms) = (w.next()?, w.next()?);
            if perms != "rw-p" {
                return None;
            }
            let (a, b) = range.split_once('-')?;
            Some((u64::from_str_radix(b, 16).ok()? - u64::from_str_radix(a, 16).ok()?) >> 20)
        })
        .max()
        .unwrap_or(0)
}

struct Probe {
    start: Instant,
    committed0: i64,
}

impl Probe {
    fn finish(&self, status: String, extra: String) -> ! {
        let s = |k| proc_kb("/proc/self/status", k) / 1024;
        println!(
            "RESULT {}\tms={} rss_mb={} peak_rss_mb={} vm_size_mb={} vm_peak_mb={} committed_delta_mb={} {}",
            status.replace(['\n', '\t'], " "),
            self.start.elapsed().as_millis(),
            s("VmRSS"),
            s("VmHWM"),
            s("VmSize"),
            s("VmPeak"),
            (committed_kb() - self.committed0) / 1024,
            extra
        );
        std::io::stdout().flush().ok();
        std::process::exit(0)
    }

    fn check<T>(&self, what: &str, r: Result<T, String>) -> T {
        match r {
            Ok(v) => v,
            Err(e) => self.finish(format!("fail: {what}: {e}"), String::new()),
        }
    }
}

/// n connections, each used once and kept open.
fn hold<E: Db>(p: &Probe, n: usize, kind: &str, dir: &str) -> Vec<E> {
    let mut v = Vec::new();
    for i in 0..n {
        let path = match kind {
            "samefile" => format!("{dir}/same.db"),
            "files" => format!("{dir}/f{i}.db"),
            _ => ":memory:".to_string(),
        };
        let db = p.check("open", E::open(&path));
        p.check(
            "use",
            db.exec("PRAGMA synchronous=OFF; CREATE TABLE IF NOT EXISTS t(a INTEGER PRIMARY KEY, b TEXT); INSERT OR REPLACE INTO t VALUES(1,'x')"),
        );
        v.push(db);
        eprintln!("progress {}", i + 1);
    }
    v
}

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

fn spawn_status(mut c: Command) -> String {
    match c.status() {
        Ok(s) if s.success() => "ok".to_string(),
        Ok(s) => format!("exit {s}"),
        Err(e) => format!("error {}", e.raw_os_error().unwrap_or(0)),
    }
}

fn run<E: Db>(p: &Probe, args: &[String]) {
    let num = |i: usize| -> usize { args[i].parse().expect("a number") };
    let dir = std::env::var("PROBE_DIR").unwrap_or_else(|_| ".".into());
    match args[0].as_str() {
        // open N mem|samefile|files
        "open" => {
            let v = hold::<E>(p, num(1), &args[2], &dir);
            p.finish("ok".into(), format!("opened={}", v.len()));
        }
        // blob HELD BYTES: one value of BYTES with HELD other connections open
        "blob" => {
            let _held = hold::<E>(p, num(1), "mem", &dir);
            let db = p.check("open", E::open(":memory:"));
            let n = p.check("select", db.int(&format!("SELECT length(randomblob({}))", num(2))));
            p.finish(format!("ok len={n}"), String::new());
        }
        // rows HELD N: N rows of 1 MB in one statement
        "rows" => {
            let _held = hold::<E>(p, num(1), "mem", &dir);
            let db = p.check("open", E::open(":memory:"));
            p.check("create", db.exec("CREATE TABLE r(b)"));
            p.check(
                "insert",
                db.exec(&format!(
                    "INSERT INTO r WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<{}) SELECT zeroblob(1000000) FROM c",
                    num(2)
                )),
            );
            let n = p.check("sum", db.int("SELECT sum(length(b)) FROM r"));
            p.finish(format!("ok sum={n}"), String::new());
        }
        // spawn N: child processes with N connections open
        "spawn" => {
            let _held = hold::<E>(p, num(1), "mem", &dir);
            let vma = largest_vma_mb();
            let plain = spawn_status(Command::new("true"));
            let mut c = Command::new("true");
            // (setting the user, even to the same one, makes std fork)
            c.uid(unsafe { libc::getuid() });
            let with_uid = spawn_status(c);
            let pid = unsafe { libc::fork() };
            let raw = if pid == 0 {
                unsafe { libc::_exit(0) }
            } else if pid < 0 {
                format!("error {}", errno())
            } else {
                let mut st: c_int = 0;
                unsafe { libc::waitpid(pid, &mut st, 0) };
                "ok".to_string()
            };
            p.finish(format!("command={plain} command_uid={with_uid} fork={raw}"), format!("largest_vma_mb={vma}"));
        }
        // neighbor N MB: with N connections open, another process asks for MB
        "neighbor" => {
            let _held = hold::<E>(p, num(1), "mem", &dir);
            let exe = std::env::current_exe().expect("exe");
            let out = Command::new(exe).args(["orig", "alloc", &args[2]]).output();
            let got = match out {
                Ok(o) => String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .find_map(|l| l.strip_prefix("RESULT ").map(|r| r.split('\t').next().unwrap_or("").to_string()))
                    .unwrap_or_else(|| format!("died {}", o.status)),
                Err(e) => format!("spawn error {}", e.raw_os_error().unwrap_or(0)),
            };
            p.finish(format!("neighbor {got}"), String::new());
        }
        // alloc MB
        "alloc" => {
            let mut v: Vec<u8> = Vec::new();
            let ok = v.try_reserve_exact(num(1) << 20).is_ok();
            std::hint::black_box(&v);
            p.finish(if ok { "ok".into() } else { "refused".into() }, String::new());
        }
        // cycle N mem|file
        "cycle" => {
            let n = num(1);
            let path = if args[2] == "file" { format!("{dir}/c.db") } else { ":memory:".to_string() };
            let mut sum = 0;
            for _ in 0..n {
                let db = p.check("open", E::open(&path));
                p.check("create", db.exec("PRAGMA synchronous=OFF; CREATE TABLE IF NOT EXISTS t(a)"));
                sum += p.check("count", db.int("SELECT count(*)+1 FROM t"));
            }
            p.finish(format!("ok sum={sum}"), String::new());
        }
        // threads T N: T threads, each N open/query/close
        "threads" => {
            let (t, n) = (num(1), num(2));
            let hs: Vec<_> = (0..t)
                .map(|_| {
                    std::thread::spawn(move || -> Result<i64, String> {
                        let mut sum = 0;
                        for _ in 0..n {
                            let db = E::open(":memory:")?;
                            db.exec("CREATE TABLE t(a); INSERT INTO t VALUES(1)")?;
                            sum += db.int("SELECT sum(a) FROM t")?;
                        }
                        Ok(sum)
                    })
                })
                .collect();
            let mut total = 0;
            for h in hs {
                total += p.check("thread", h.join().unwrap_or_else(|_| Err("panic".into())));
            }
            p.finish(format!("ok sum={total}"), String::new());
        }
        // rss N: resident memory per held connection
        "rss" => {
            let n = num(1);
            let before = proc_kb("/proc/self/status", "VmRSS");
            let held = hold::<E>(p, n, "mem", &dir);
            let per = (proc_kb("/proc/self/status", "VmRSS") - before) / n as i64;
            p.finish(format!("ok opened={}", held.len()), format!("per_conn_kb={per}"));
        }
        // retain blob|rows SIZE: resident memory after the large data is gone
        "retain" => {
            let db = p.check("open", E::open(":memory:"));
            if args[1] == "blob" {
                p.check("select", db.int(&format!("SELECT length(randomblob({}))", num(2))));
            } else {
                p.check("create", db.exec("CREATE TABLE r(b)"));
                p.check(
                    "insert",
                    db.exec(&format!(
                        "INSERT INTO r WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<{}) SELECT zeroblob(1000000) FROM c",
                        num(2)
                    )),
                );
                p.check("drop", db.exec("DROP TABLE r; VACUUM"));
            }
            p.check("after", db.int("SELECT 1"));
            p.finish("ok".into(), String::new());
        }
        other => panic!("unknown scenario {other}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let p = Probe { start: Instant::now(), committed0: committed_kb() };
    if std::env::var_os("PROBE_MLOCKALL").is_some() {
        // what real-time programs and secret keepers do first
        if unsafe { libc::mlockall(libc::MCL_CURRENT | libc::MCL_FUTURE) } != 0 {
            p.finish(format!("mlockall failed {}", errno()), String::new());
        }
    }
    match args[0].as_str() {
        "orig" => run::<Orig>(&p, &args[1..]),
        "ox" => run::<Ox>(&p, &args[1..]),
        e => panic!("unknown engine {e}"),
    }
}
