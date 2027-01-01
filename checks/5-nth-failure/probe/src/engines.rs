//! SQLite in C and ox-sqlite behind one trait, and the switches of the faults.
use std::ffi::{c_char, c_int, c_long, c_void, CStr, CString};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};

pub type Row = Vec<(u8, Vec<u8>)>; // (type, bytes)

pub trait Engine {
    /// `unix`: by the VFS of that name, which is the default of C, not of ox-sqlite
    fn open(&mut self, path: &str, unix: bool) -> i32;
    /// 0, or the extended result code
    fn exec(&mut self, sql: &str) -> i32;
    fn rows(&mut self, sql: &str, f: &mut dyn FnMut(Row)) -> i32;
    fn autocommit(&mut self) -> bool;
    fn close(&mut self) -> i32;
    fn memory_used(&mut self) -> i64;
    /// SQLITE_DBSTATUS_LOOKASIDE_: most in use, taken from it, too large for it, none free
    fn lookaside(&mut self) -> [i64; 4];
}

pub fn int(e: &mut dyn Engine, sql: &str) -> Result<i64, i32> {
    let mut v = None;
    match e.rows(sql, &mut |r| v = std::str::from_utf8(&r[0].1).ok().and_then(|s| s.parse().ok())) {
        0 => v.ok_or(-1),
        rc => Err(rc),
    }
}

fn fnv(h: &mut u64, b: &[u8]) {
    for x in b {
        *h = (*h ^ *x as u64).wrapping_mul(0x100_0000_01b3);
    }
}

/// A number for all that the database `main` holds: the schema (without page numbers) and every
/// row of every table. Of a virtual table its own rows, not those of the tables behind it.
pub fn digest(e: &mut dyn Engine) -> Result<u64, i32> {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut tables = Vec::new();
    let rc = e.rows("SELECT type, name, tbl_name, sql FROM main.sqlite_schema ORDER BY type, name", &mut |r| {
        r.iter().for_each(|(t, b)| { fnv(&mut h, &[*t, 255]); fnv(&mut h, b) });
        if r[0].1 == b"table" {
            let text = |i: usize| String::from_utf8_lossy(&r[i].1).into_owned();
            tables.push((text(1), text(3).starts_with("CREATE VIRTUAL")));
        }
    });
    if rc != 0 { return Err(rc); }
    let behind: Vec<String> = tables.iter().filter(|t| t.1).map(|t| format!("{}_", t.0)).collect();
    for (name, is_virtual) in &tables {
        if behind.iter().any(|b| name.starts_with(b.as_str())) { continue; }
        fnv(&mut h, name.as_bytes());
        let sql = if *is_virtual { format!("SELECT rowid, * FROM main.\"{name}\" ORDER BY rowid") }
                  else { format!("SELECT * FROM main.\"{name}\" NOT INDEXED") };
        let rc = e.rows(&sql, &mut |r| {
            fnv(&mut h, b"row");
            r.iter().for_each(|(t, b)| { fnv(&mut h, &[*t, 255]); fnv(&mut h, &(b.len() as u32).to_le_bytes()); fnv(&mut h, b) });
        });
        if rc != 0 { return Err(rc); }
    }
    Ok(h)
}

// ---------------------------------------------------------------- SQLite in C

#[repr(C)]
struct MemMethods {
    malloc: Option<extern "C" fn(c_int) -> *mut c_void>,
    free: Option<extern "C" fn(*mut c_void)>,
    realloc: Option<extern "C" fn(*mut c_void, c_int) -> *mut c_void>,
    size: Option<extern "C" fn(*mut c_void) -> c_int>,
    roundup: Option<extern "C" fn(c_int) -> c_int>,
    init: Option<extern "C" fn(*mut c_void) -> c_int>,
    shutdown: Option<extern "C" fn(*mut c_void)>,
    data: *mut c_void,
}

extern "C" {
    fn sqlite3_config(op: c_int, ...) -> c_int;
    fn sqlite3_initialize() -> c_int;
    fn sqlite3_open_v2(f: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_exec(db: *mut c_void, sql: *const c_char, cb: *const c_void, arg: *mut c_void, err: *mut *mut c_char) -> c_int;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const c_char, n: c_int, st: *mut *mut c_void, tail: *mut *const c_char) -> c_int;
    fn sqlite3_step(st: *mut c_void) -> c_int;
    fn sqlite3_finalize(st: *mut c_void) -> c_int;
    fn sqlite3_column_count(st: *mut c_void) -> c_int;
    fn sqlite3_column_type(st: *mut c_void, i: c_int) -> c_int;
    fn sqlite3_column_int64(st: *mut c_void, i: c_int) -> i64;
    fn sqlite3_column_double(st: *mut c_void, i: c_int) -> f64;
    fn sqlite3_column_blob(st: *mut c_void, i: c_int) -> *const u8;
    fn sqlite3_column_bytes(st: *mut c_void, i: c_int) -> c_int;
    fn sqlite3_extended_errcode(db: *mut c_void) -> c_int;
    fn sqlite3_get_autocommit(db: *mut c_void) -> c_int;
    fn sqlite3_memory_used() -> i64;
    fn sqlite3_free(p: *mut c_void);
    fn sqlite3_db_status(db: *mut c_void, op: c_int, now: *mut c_int, most: *mut c_int, reset: c_int) -> c_int;

    fn nth_arm(kind: c_int, n: c_long, stay: c_int, dir: *const c_char);
    fn nth_disarm();
    fn nth_count() -> c_long;
    fn nth_fired() -> c_long;
    fn nth_first() -> *const c_char;
    pub fn nth_trace(on: c_int);
}

static REAL: std::sync::OnceLock<(extern "C" fn(c_int) -> *mut c_void, extern "C" fn(*mut c_void, c_int) -> *mut c_void)> = std::sync::OnceLock::new();
/// Engines made from now on have no lookaside (small allocations that never reach malloc)
pub static LOOKASIDE_OFF: AtomicBool = AtomicBool::new(false);
static ARMED: AtomicBool = AtomicBool::new(false);
static STAY: AtomicBool = AtomicBool::new(false);
static AT: AtomicI64 = AtomicI64::new(0);
static COUNT: AtomicI64 = AtomicI64::new(0);
static FIRED: AtomicI64 = AtomicI64::new(0);

fn fails() -> bool {
    if !ARMED.load(Relaxed) { return false; }
    let n = COUNT.fetch_add(1, Relaxed) + 1;
    let hit = n == AT.load(Relaxed) || (STAY.load(Relaxed) && n > AT.load(Relaxed));
    if hit { FIRED.fetch_add(1, Relaxed); }
    hit
}
extern "C" fn c_malloc(n: c_int) -> *mut c_void {
    if fails() { ptr::null_mut() } else { REAL.get().unwrap().0(n) }
}
extern "C" fn c_realloc(p: *mut c_void, n: c_int) -> *mut c_void {
    if fails() { ptr::null_mut() } else { REAL.get().unwrap().1(p, n) }
}

pub struct C(*mut c_void);
impl C {
    pub fn new() -> C {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| unsafe {
            let mut m: MemMethods = std::mem::zeroed();
            assert_eq!(sqlite3_config(5, &mut m as *mut MemMethods), 0); // GETMALLOC
            REAL.get_or_init(|| (m.malloc.unwrap(), m.realloc.unwrap()));
            m.malloc = Some(c_malloc);
            m.realloc = Some(c_realloc);
            assert_eq!(sqlite3_config(4, &mut m as *mut MemMethods), 0); // MALLOC
            if LOOKASIDE_OFF.load(Relaxed) { assert_eq!(sqlite3_config(13, 0 as c_int, 0 as c_int), 0); } // LOOKASIDE
            assert_eq!(sqlite3_initialize(), 0);
        });
        C(ptr::null_mut())
    }
    fn code(&self, rc: c_int) -> i32 {
        let x = unsafe { sqlite3_extended_errcode(self.0) };
        if x & 0xff == rc & 0xff { x } else { rc }
    }
}
impl Engine for C {
    fn open(&mut self, path: &str, unix: bool) -> i32 {
        let p = CString::new(path).unwrap();
        let rc = unsafe { sqlite3_open_v2(p.as_ptr(), &mut self.0, 6, if unix { c"unix".as_ptr() } else { ptr::null() }) };
        if rc == 0 || self.0.is_null() { rc } else { self.code(rc) }
    }
    fn exec(&mut self, sql: &str) -> i32 {
        let s = CString::new(sql).unwrap();
        // (with the message, as ox-sqlite's function always does: it is an allocation too)
        let mut msg = ptr::null_mut();
        let rc = unsafe { sqlite3_exec(self.0, s.as_ptr(), ptr::null(), ptr::null_mut(), &mut msg) };
        unsafe { sqlite3_free(msg.cast()) };
        if rc == 0 { 0 } else { self.code(rc) }
    }
    fn rows(&mut self, sql: &str, f: &mut dyn FnMut(Row)) -> i32 {
        unsafe {
            let mut st = ptr::null_mut();
            let rc = sqlite3_prepare_v2(self.0, sql.as_ptr().cast(), sql.len() as c_int, &mut st, ptr::null_mut());
            if rc != 0 { return self.code(rc); }
            loop {
                match sqlite3_step(st) {
                    100 => f((0..sqlite3_column_count(st)).map(|i| {
                        let t = sqlite3_column_type(st, i);
                        (t as u8, match t {
                            1 => sqlite3_column_int64(st, i).to_string().into_bytes(),
                            2 => sqlite3_column_double(st, i).to_bits().to_string().into_bytes(),
                            5 => Vec::new(),
                            _ => {
                                let p = sqlite3_column_blob(st, i);
                                let n = sqlite3_column_bytes(st, i) as usize;
                                if p.is_null() { Vec::new() } else { std::slice::from_raw_parts(p, n).to_vec() }
                            }
                        })
                    }).collect()),
                    101 => { sqlite3_finalize(st); return 0; }
                    rc => { let x = self.code(rc); sqlite3_finalize(st); return x; }
                }
            }
        }
    }
    fn autocommit(&mut self) -> bool { unsafe { sqlite3_get_autocommit(self.0) != 0 } }
    fn close(&mut self) -> i32 {
        let rc = unsafe { sqlite3_close(self.0) };
        if rc == 0 { self.0 = ptr::null_mut(); }
        rc
    }
    fn memory_used(&mut self) -> i64 { unsafe { sqlite3_memory_used() } }
    fn lookaside(&mut self) -> [i64; 4] {
        [0, 4, 5, 6].map(|op| {
            let (mut now, mut most) = (0, 0);
            assert_eq!(unsafe { sqlite3_db_status(self.0, op, &mut now, &mut most, 0) }, 0);
            most as i64
        })
    }
}

// ---------------------------------------------------------------- ox-sqlite

use ox_sqlite::{sqlite3, Arg, Config, DbStatus, Handle, Library, OpenFlags, Step};

pub struct Ox(Library<'static>, Option<Handle<sqlite3>>);
impl Ox {
    pub fn new() -> Ox {
        let mut l = Library::new();
        if LOOKASIDE_OFF.load(Relaxed) { l.sqlite3_config(Config::SQLITE_CONFIG_LOOKASIDE, &mut [Arg::Int(0), Arg::Int(0)]).expect("lookaside"); }
        l.sqlite3_initialize().expect("initialize");
        Ox(l, None)
    }
}
fn code(e: ox_sqlite::Error) -> i32 { if e.extended_code & 0xff == e.code & 0xff { e.extended_code } else { e.code } }
impl Engine for Ox {
    fn open(&mut self, path: &str, unix: bool) -> i32 {
        let flags = OpenFlags::SQLITE_OPEN_READWRITE | OpenFlags::SQLITE_OPEN_CREATE;
        match self.0.sqlite3_open_v2(path, flags, unix.then_some("unix")) { Ok(h) => { self.1 = Some(h); 0 } Err(e) => code(e) }
    }
    fn exec(&mut self, sql: &str) -> i32 {
        let Some(db) = self.1 else { return 21 };
        self.0.sqlite3_exec(db, sql, None).map_or_else(code, |_| 0)
    }
    fn rows(&mut self, sql: &str, f: &mut dyn FnMut(Row)) -> i32 {
        let Some(db) = self.1 else { return 21 };
        let l = &mut self.0;
        let st = match l.sqlite3_prepare_v2(db, Some(sql.as_bytes())) { Ok((st, _)) => st.expect("a statement"), Err(e) => return code(e) };
        loop {
            match l.sqlite3_step(st) {
                Ok(Step::Row) => {
                    let n = l.sqlite3_column_count(st);
                    let mut row = Vec::new();
                    for i in 0..n {
                        let t = l.sqlite3_column_type(st, i).0;
                        row.push((t as u8, match t {
                            1 => l.sqlite3_column_int64(st, i).to_string().into_bytes(),
                            2 => l.sqlite3_column_double(st, i).to_bits().to_string().into_bytes(),
                            5 => Vec::new(),
                            _ => l.sqlite3_column_blob(st, i).map(|b| b.to_vec()).unwrap_or_default(),
                        }));
                    }
                    f(row)
                }
                Ok(Step::Done) => { let _ = l.sqlite3_finalize(st); return 0; }
                Err(e) => { let _ = l.sqlite3_finalize(st); return code(e); }
            }
        }
    }
    fn autocommit(&mut self) -> bool { self.1.is_none_or(|db| self.0.sqlite3_get_autocommit(db) != 0) }
    fn close(&mut self) -> i32 {
        let Some(db) = self.1 else { return 0 };
        match self.0.sqlite3_close(db) { Ok(()) => { self.1 = None; 0 } Err(e) => code(e) }
    }
    fn memory_used(&mut self) -> i64 { self.0.sqlite3_memory_used() }
    fn lookaside(&mut self) -> [i64; 4] {
        use DbStatus as S;
        let db = self.1.expect("open");
        [S::SQLITE_DBSTATUS_LOOKASIDE_USED, S::SQLITE_DBSTATUS_LOOKASIDE_HIT, S::SQLITE_DBSTATUS_LOOKASIDE_MISS_SIZE, S::SQLITE_DBSTATUS_LOOKASIDE_MISS_FULL]
            .map(|op| self.0.sqlite3_db_status(db, op, 0).expect("db_status").1 as i64)
    }
}

pub fn engine(ox: bool) -> Box<dyn Engine> { if ox { Box::new(Ox::new()) } else { Box::new(C::new()) } }

// ---------------------------------------------------------------- the faults

pub const KINDS: [(&str, c_int); 7] = [("alloc", 0), ("read", 1), ("write", 2), ("full", 3), ("sync", 4), ("truncate", 5), ("lie", 6)];

/// A fault in the source of ox-sqlite itself (../patch_ox.sh), in this process and its children
pub fn plant(n: i64) {
    #[cfg(feature = "planted")]
    ox_sqlite::nth_plant::set(n);
    #[cfg(not(feature = "planted"))]
    assert!(n == 0, "built without the plants");
}

/// From now on the `n`th fails (0: none does, they are only counted); `stay`: and each after it.
pub fn arm(kind: &str, n: i64, stay: bool, dir: &str) {
    let k = KINDS.iter().find(|k| k.0 == kind).expect("kind").1;
    if k != 0 {
        let d = CString::new(format!("{dir}/")).unwrap();
        // (not 0: with `stay`, each one would fail)
        unsafe { nth_arm(k, if n == 0 { c_long::MAX } else { n as c_long }, stay as c_int, d.as_ptr()) }
        return;
    }
    let at = if n == 0 { i64::MAX } else { n };
    (AT.store(at, Relaxed), STAY.store(stay, Relaxed), COUNT.store(0, Relaxed), FIRED.store(0, Relaxed));
    ARMED.store(true, Relaxed);
    #[cfg(feature = "patched")]
    ox_sqlite::nth_fault::arm(at, stay);
}
pub fn disarm() {
    unsafe { nth_disarm() }
    ARMED.store(false, Relaxed);
    #[cfg(feature = "patched")]
    ox_sqlite::nth_fault::disarm();
}
/// (how many there were, how many failed, which was the first that failed)
pub fn counted(kind: &str, ox: bool) -> (i64, i64, String) {
    if kind != "alloc" {
        return unsafe { (nth_count(), nth_fired(), CStr::from_ptr(nth_first()).to_string_lossy().into_owned()) };
    }
    #[cfg(feature = "patched")]
    if ox { return (ox_sqlite::nth_fault::count(), ox_sqlite::nth_fault::fired(), String::new()); }
    assert!(!ox, "allocations of ox-sqlite need the patched copy");
    (COUNT.load(Relaxed), FIRED.load(Relaxed), String::new())
}
