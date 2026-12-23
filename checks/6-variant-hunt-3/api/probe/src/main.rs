// The safe API of ox-sqlite against the original's C API, third hunt.
// usage: api3-probe <orig|ox> <case> <directory>
// One engine and one case per process. Prints k=v lines; part.sh compares
// them. Each case is written twice, once per engine: orig.rs and ox.rs.
mod orig;
mod ox;

use std::io::Write;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;

/// Larger than the 64 MiB instance under part.sh's ulimit, but fine for C.
pub const BIG: usize = 100 << 20;
pub const BIG_SQL: usize = 80 << 20;
/// More than any length SQLite takes (2^31 - 1).
pub const HUGE: usize = (1usize << 31) + 16;
/// The error text of a callback that does not fit the heap limit.
pub const BIG_TEXT: usize = 4 << 20;

pub fn say(k: &str, v: impl std::fmt::Display) {
    println!("{k}={v}");
    let _ = std::io::stdout().flush();
}

static LIVE: AtomicI64 = AtomicI64::new(0);
pub static COUNT: AtomicI64 = AtomicI64::new(0);
static LOG: Mutex<String> = Mutex::new(String::new());

/// What a callback holds: the count says how many were not freed yet.
pub struct Tok;
impl Tok {
    pub fn new() -> Tok {
        LIVE.fetch_add(1, Ordering::SeqCst);
        Tok
    }
    pub fn touch(&self) {}
}
impl Drop for Tok {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::SeqCst);
    }
}
pub fn live() -> i64 {
    LIVE.load(Ordering::SeqCst)
}
pub fn log(s: &str) {
    let mut g = LOG.lock().unwrap();
    g.push_str(s);
    g.push(';');
}
pub fn take_log() -> String {
    std::mem::take(&mut *LOG.lock().unwrap())
}

/// `BIG_SQL` bytes of comment, in one allocation (the ulimit is tight).
pub fn big_sql() -> String {
    let mut s = String::with_capacity(BIG_SQL + 64);
    s.push_str("SELECT 1 /* ");
    s.extend(std::iter::repeat('x').take(BIG_SQL));
    s.push_str(" */");
    s
}
/// The same shape in UTF-16LE, `BIG_SQL` bytes in all, without a NUL.
pub fn big_sql16() -> Vec<u8> {
    let mut v: Vec<u8> = Vec::with_capacity(BIG_SQL + 64);
    for b in "SELECT 1 /* ".bytes() {
        v.push(b);
        v.push(0);
    }
    while v.len() < BIG_SQL {
        v.push(b'x');
        v.push(0);
    }
    for b in " */".bytes() {
        v.push(b);
        v.push(0);
    }
    v
}
pub fn big_text(n: usize) -> String {
    let mut s = String::with_capacity(n + 1);
    s.extend(std::iter::repeat('a').take(n));
    s
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() != 4 {
        eprintln!("usage: api3-probe <orig|ox> <case> <directory>");
        std::process::exit(2);
    }
    match a[1].as_str() {
        "orig" => unsafe { orig::run(&a[2], &a[3]) },
        "ox" => ox::run(&a[2], &a[3]),
        _ => std::process::exit(2),
    }
}
