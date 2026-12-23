//! The allocator, seen through SQLite's C API: `memory-probe orig|ox CASE`.
//! One engine and one case per process. Every case is written once, over the
//! trait `Engine`, so both engines get the same calls.
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_uchar, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;

trait Engine: Sized {
    /// a block of sqlite3_malloc64
    type Block: Copy;
    type Db: Copy;
    /// ox-sqlite: a new instance. The original has one per process.
    fn new() -> Self;
    fn malloc(&mut self, n: u64) -> Option<Self::Block>;
    fn realloc(&mut self, p: Option<Self::Block>, n: u64) -> Option<Self::Block>;
    fn free(&mut self, p: Self::Block);
    fn msize(&mut self, p: Self::Block) -> u64;
    fn used(&mut self) -> i64;
    fn write(&mut self, p: Self::Block, b: &[u8]);
    fn read(&mut self, p: Self::Block, n: usize) -> Vec<u8>;
    fn open(&mut self) -> Self::Db;
    fn close(&mut self, db: Self::Db) -> i32;
    fn exec(&mut self, db: Self::Db, sql: &str) -> i32;
    /// The first column of every row, or err(CODE).
    fn text(&mut self, db: Self::Db, sql: &str) -> String;
    fn serialize(&mut self, db: Self::Db) -> Vec<u8>;
}

// ---------------------------------------------------------------- C

extern "C" {
    fn sqlite3_open(f: *const c_char, db: *mut *mut c_void) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_exec(
        db: *mut c_void,
        sql: *const c_char,
        cb: *const c_void,
        arg: *mut c_void,
        err: *mut *mut c_char,
    ) -> c_int;
    fn sqlite3_prepare_v2(
        db: *mut c_void,
        sql: *const c_char,
        n: c_int,
        st: *mut *mut c_void,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_step(st: *mut c_void) -> c_int;
    fn sqlite3_finalize(st: *mut c_void) -> c_int;
    fn sqlite3_column_text(st: *mut c_void, i: c_int) -> *const c_char;
    fn sqlite3_malloc64(n: u64) -> *mut c_void;
    fn sqlite3_realloc64(p: *mut c_void, n: u64) -> *mut c_void;
    fn sqlite3_free(p: *mut c_void);
    fn sqlite3_msize(p: *mut c_void) -> u64;
    fn sqlite3_memory_used() -> i64;
    fn sqlite3_serialize(
        db: *mut c_void,
        schema: *const c_char,
        size: *mut i64,
        flags: u32,
    ) -> *mut c_uchar;
}

struct Orig;

fn some(p: *mut c_void) -> Option<*mut c_void> {
    if p.is_null() {
        None
    } else {
        Some(p)
    }
}

impl Engine for Orig {
    type Block = *mut c_void;
    type Db = *mut c_void;
    fn new() -> Self {
        Orig
    }
    fn malloc(&mut self, n: u64) -> Option<*mut c_void> {
        some(unsafe { sqlite3_malloc64(n) })
    }
    fn realloc(&mut self, p: Option<*mut c_void>, n: u64) -> Option<*mut c_void> {
        some(unsafe { sqlite3_realloc64(p.unwrap_or(ptr::null_mut()), n) })
    }
    fn free(&mut self, p: *mut c_void) {
        unsafe { sqlite3_free(p) }
    }
    fn msize(&mut self, p: *mut c_void) -> u64 {
        unsafe { sqlite3_msize(p) }
    }
    fn used(&mut self) -> i64 {
        unsafe { sqlite3_memory_used() }
    }
    fn write(&mut self, p: *mut c_void, b: &[u8]) {
        unsafe { ptr::copy_nonoverlapping(b.as_ptr(), p.cast::<u8>(), b.len()) }
    }
    fn read(&mut self, p: *mut c_void, n: usize) -> Vec<u8> {
        unsafe { std::slice::from_raw_parts(p.cast::<u8>(), n) }.to_vec()
    }
    fn open(&mut self) -> *mut c_void {
        let name = CString::new(":memory:").unwrap();
        let mut db = ptr::null_mut();
        assert_eq!(unsafe { sqlite3_open(name.as_ptr(), &mut db) }, 0, "open");
        db
    }
    fn close(&mut self, db: *mut c_void) -> i32 {
        unsafe { sqlite3_close(db) }
    }
    fn exec(&mut self, db: *mut c_void, sql: &str) -> i32 {
        let s = CString::new(sql).unwrap();
        unsafe {
            sqlite3_exec(
                db,
                s.as_ptr(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        }
    }
    fn text(&mut self, db: *mut c_void, sql: &str) -> String {
        let mut st = ptr::null_mut();
        let mut out = Vec::new();
        unsafe {
            let n = sql.len() as c_int;
            let rc = sqlite3_prepare_v2(db, sql.as_ptr().cast(), n, &mut st, ptr::null_mut());
            if rc != 0 {
                return format!("err({rc})");
            }
            loop {
                let rc = sqlite3_step(st);
                if rc != 100 {
                    sqlite3_finalize(st);
                    return if rc == 101 {
                        out.join(" ")
                    } else {
                        format!("err({rc})")
                    };
                }
                let p = sqlite3_column_text(st, 0);
                out.push(if p.is_null() {
                    "NULL".to_string()
                } else {
                    CStr::from_ptr(p).to_string_lossy().into_owned()
                });
            }
        }
    }
    fn serialize(&mut self, db: *mut c_void) -> Vec<u8> {
        let name = CString::new("main").unwrap();
        let mut n = 0i64;
        unsafe {
            let p = sqlite3_serialize(db, name.as_ptr(), &mut n, 0);
            assert!(!p.is_null(), "serialize");
            let v = std::slice::from_raw_parts(p, n as usize).to_vec();
            sqlite3_free(p.cast());
            v
        }
    }
}

// ---------------------------------------------------------------- ox

use ox_sqlite::{sqlite3, Alloc, Handle, Library, SerializeFlags, Step};

struct Ox(Library<'static>);

impl Engine for Ox {
    type Block = Handle<Alloc>;
    type Db = Handle<sqlite3>;
    fn new() -> Self {
        Ox(Library::new())
    }
    fn malloc(&mut self, n: u64) -> Option<Handle<Alloc>> {
        self.0.sqlite3_malloc64(n)
    }
    fn realloc(&mut self, p: Option<Handle<Alloc>>, n: u64) -> Option<Handle<Alloc>> {
        self.0.sqlite3_realloc64(p, n)
    }
    fn free(&mut self, p: Handle<Alloc>) {
        self.0.sqlite3_free(p)
    }
    fn msize(&mut self, p: Handle<Alloc>) -> u64 {
        self.0.sqlite3_msize(p)
    }
    fn used(&mut self) -> i64 {
        self.0.sqlite3_memory_used()
    }
    fn write(&mut self, p: Handle<Alloc>, b: &[u8]) {
        self.0.alloc_bytes(p, b.len()).copy_from_slice(b)
    }
    fn read(&mut self, p: Handle<Alloc>, n: usize) -> Vec<u8> {
        self.0.alloc_bytes(p, n).to_vec()
    }
    fn open(&mut self) -> Handle<sqlite3> {
        self.0.sqlite3_open(":memory:").expect("open")
    }
    fn close(&mut self, db: Handle<sqlite3>) -> i32 {
        match self.0.sqlite3_close(db) {
            Ok(()) => 0,
            Err(e) => e.code,
        }
    }
    fn exec(&mut self, db: Handle<sqlite3>, sql: &str) -> i32 {
        match self.0.sqlite3_exec(db, sql, None) {
            Ok(()) => 0,
            Err(e) => e.code,
        }
    }
    fn text(&mut self, db: Handle<sqlite3>, sql: &str) -> String {
        let st = match self.0.sqlite3_prepare_v2(db, Some(sql.as_bytes())) {
            Ok((st, _)) => st.expect("a statement"),
            Err(e) => return format!("err({})", e.code),
        };
        let mut out = Vec::new();
        loop {
            match self.0.sqlite3_step(st) {
                Ok(Step::Row) => {}
                Ok(Step::Done) => {
                    let _ = self.0.sqlite3_finalize(st);
                    return out.join(" ");
                }
                Err(e) => {
                    let _ = self.0.sqlite3_finalize(st);
                    return format!("err({})", e.code);
                }
            }
            out.push(match self.0.sqlite3_column_text(st, 0) {
                Some(s) => s.to_string_lossy().into_owned(),
                None => "NULL".to_string(),
            });
        }
    }
    fn serialize(&mut self, db: Handle<sqlite3>) -> Vec<u8> {
        let (p, n) = self
            .0
            .sqlite3_serialize(db, Some("main"), SerializeFlags(0));
        let p = p.expect("serialize");
        let v = self.0.alloc_bytes(p, n as usize).to_vec();
        self.0.sqlite3_free(p);
        v
    }
}

// ---------------------------------------------------------------- the cases

/// The same numbers on every run.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

fn pattern(n: usize, seed: usize) -> Vec<u8> {
    (0..n).map(|i| ((i * 31 + seed * 17) % 251) as u8).collect()
}

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &c| {
        (h ^ c as u64).wrapping_mul(0x100_0000_01b3)
    })
}

fn panic_text(e: &(dyn std::any::Any + Send)) -> String {
    let s = match e.downcast_ref::<String>() {
        Some(s) => s.clone(),
        None => e
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .unwrap_or_default(),
    };
    s.replace(['\n', '\t'], " ").chars().take(200).collect()
}

/// Sizes on both sides of what the allocator rounds to: 16 bytes, an eighth
/// of a power of two, 2 KiB. SQLite adds 8 bytes to each.
fn edge_sizes() -> Vec<u64> {
    let mut v = vec![1, 7, 8, 9];
    for edge in [
        16, 32, 1024, 1152, 2048, 4096, 8192, 14336, 16352, 16368, 16384, 18416, 18432, 20480,
        65536, 131072, 1_000_000,
    ] {
        for d in [-9i64, -8, -7, 0, 1] {
            v.push((edge + d) as u64);
        }
    }
    v
}

/// Every size to every other: the bytes stay, the block after it too.
fn realloc_contents<E: Engine>(e: &mut E) -> String {
    let sizes = edge_sizes();
    let (mut moved_wrong, mut neighbour_wrong, mut sizes_sum) = (0, 0, 0u64);
    for (i, &from) in sizes.iter().enumerate() {
        for (j, &to) in sizes.iter().enumerate() {
            let old = pattern(from as usize, i);
            let p = e.malloc(from).expect("malloc");
            e.write(p, &old);
            let q = e.malloc(40).expect("malloc");
            e.write(q, &pattern(40, j));
            let p = e.realloc(Some(p), to).expect("realloc");
            let keep = from.min(to) as usize;
            if e.read(p, keep) != old[..keep] {
                moved_wrong += 1;
            }
            sizes_sum += e.msize(p);
            e.write(p, &pattern(to as usize, j + 1));
            if e.read(q, 40) != pattern(40, j) {
                neighbour_wrong += 1;
            }
            e.free(q);
            e.free(p);
        }
    }
    format!(
        "pairs={} contents_wrong={moved_wrong} neighbour_wrong={neighbour_wrong} msize_sum={sizes_sum} used={}",
        sizes.len() * sizes.len(),
        e.used()
    )
}

/// malloc, realloc and free in a fixed random order over 200 blocks.
fn random_blocks<E: Engine>(e: &mut E) -> String {
    let mut r = Rng(7);
    let mut blocks: Vec<(E::Block, Vec<u8>)> = Vec::new();
    let (mut wrong, mut most) = (0, 0);
    for round in 0..30_000 {
        let n = match r.below(5) {
            0 => 1 + r.below(100),
            1 => 1 + r.below(20_000),
            2 => 1 + r.below(300_000),
            3 => (2048 * (1 + r.below(20)) + r.below(4)).saturating_sub(25),
            _ => 4096 + r.below(600),
        };
        let i = r.below(200) as usize;
        if i >= blocks.len() {
            let b = pattern(n as usize, round);
            let p = e.malloc(n).expect("malloc");
            e.write(p, &b);
            blocks.push((p, b));
        } else if r.below(3) == 0 {
            let (p, b) = blocks.swap_remove(i);
            wrong += (e.read(p, b.len()) != b) as i32;
            e.free(p);
        } else {
            let (p, b) = &mut blocks[i];
            let q = e.realloc(Some(*p), n).expect("realloc");
            let keep = b.len().min(n as usize);
            wrong += (e.read(q, keep) != b[..keep]) as i32;
            *b = pattern(n as usize, round);
            e.write(q, b);
            *p = q;
        }
        most = most.max(e.used());
    }
    let live = e.used();
    for (p, b) in blocks {
        wrong += (e.read(p, b.len()) != b) as i32;
        e.free(p);
    }
    format!(
        "contents_wrong={wrong} most_used={most} used={live} used_after={}",
        e.used()
    )
}

/// Sizes no block can have, and what a refused realloc leaves.
fn malloc_limits<E: Engine>(e: &mut E) -> String {
    const MOST: u64 = 2_147_483_391;
    let none = |p: Option<E::Block>| p.is_none();
    let mut out = Vec::new();
    for n in [0, MOST + 1, 1 << 31, 1 << 32, (1 << 32) + 8, u64::MAX] {
        out.push(format!("malloc({n})_null={}", none(e.malloc(n))));
    }
    let p = e.malloc(MOST);
    out.push(format!("malloc({MOST})_null={}", none(p)));
    if let Some(p) = p {
        out.push(format!("msize={}", e.msize(p)));
        e.free(p);
    }
    let p = e.malloc(100).expect("malloc");
    e.write(p, &pattern(100, 1));
    for n in [MOST + 1, (1 << 32) + 8, u64::MAX] {
        out.push(format!(
            "realloc({n})_null={} kept={}",
            none(e.realloc(Some(p), n)),
            e.read(p, 100) == pattern(100, 1)
        ));
    }
    out.push(format!("used={}", e.used()));
    out.push(format!(
        "realloc(0)_null={} used={}",
        none(e.realloc(Some(p), 0)),
        e.used()
    ));
    let p = e.realloc(None, 100).expect("realloc of null");
    out.push(format!("realloc(null)_msize={}", e.msize(p)));
    e.free(p);
    out.push(format!("used={}", e.used()));
    out.join(" ")
}

/// Two blocks of 3.6 GB together; the first is made smaller.
fn shrink_large<E: Engine>(e: &mut E, second: u64) -> String {
    let a = e.malloc(2_100_000_000).expect("malloc");
    e.write(a, &pattern(1000, 3));
    let b = e.malloc(second).expect("malloc");
    match e.realloc(Some(a), 1_000_000_000) {
        Some(p) => format!(
            "shrunk msize={} kept={}",
            e.msize(p),
            e.read(p, 1000) == pattern(1000, 3)
        ),
        None => {
            e.free(b);
            "realloc to a smaller size failed".to_string()
        }
    }
}

/// Up to n blocks, until there is no memory.
fn fill<E: Engine>(e: &mut E, n: usize, size: u64) -> (usize, Vec<E::Block>) {
    let mut v = Vec::with_capacity(n);
    while v.len() < n {
        match e.malloc(size) {
            Some(p) => v.push(p),
            None => break,
        }
    }
    (v.len(), v)
}

/// 3 GB in blocks of 14,000 bytes, all freed; then other blocks. (Only each
/// block's first page is touched: about 0.9 GB is resident.)
fn freed_small_blocks<E: Engine>(e: &mut E, then: &str) -> String {
    let (n, blocks) = fill(e, 215_000, 14_000);
    for p in blocks {
        e.free(p);
    }
    let second = match then {
        "one_large_block" => format!("large={}", e.malloc(1_500_000_000).is_some()),
        "other_size" => format!("blocks={}", fill(e, 100_000, 13_000).0),
        _ => format!("blocks={}", fill(e, 215_000, 14_000).0),
    };
    format!("first={n} then_{then}: {second}")
}

/// Takes what an ox-sqlite instance has (4 GiB), and as much of the original;
/// the pages are not touched. The last blocks are of about 20 KB.
fn take_all<E: Engine>(e: &mut E) -> (Vec<E::Block>, Vec<E::Block>) {
    let (mut large, mut small) = (Vec::new(), Vec::new());
    for (size, most) in [(100_000_000u64, 43usize), (1_000_000, 100)] {
        for _ in 0..most {
            match e.malloc(size) {
                Some(p) => large.push(p),
                None => break,
            }
        }
    }
    for _ in 0..60 {
        match e.malloc(20_000) {
            Some(p) => small.push(p),
            None => break,
        }
    }
    (large, small)
}

const WORDS: &str = "WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i<3000) INSERT INTO f SELECT 'w'||i FROM c";

/// A prefix query over terms not yet written (FTS3 sorts them with qsort)
/// with 0, 20, 40 ... KB of memory left. NOMEM is right, and so is the
/// result; a panic is not.
fn full_memory_fts3<E: Engine>(e: &mut E) -> String {
    let query = "SELECT count(*) FROM f WHERE f MATCH 'w1*'";
    let db = e.open();
    assert_eq!(e.exec(db, "CREATE VIRTUAL TABLE f USING fts3(x)"), 0);
    let mut answers = 0;
    for left in 0..40 {
        assert_eq!(e.exec(db, "BEGIN"), 0, "begin");
        assert_eq!(e.exec(db, WORDS), 0, "insert");
        let (large, mut small) = take_all(e);
        for _ in 0..left {
            if let Some(p) = small.pop() {
                e.free(p);
            }
        }
        match catch_unwind(AssertUnwindSafe(|| e.text(db, query))) {
            Ok(s) if s == "1111" || s == "err(7)" => answers += 1,
            Ok(s) => return format!("wrong answer: {s}"),
            Err(p) => return format!("PANIC {}", panic_text(p.as_ref())),
        }
        for p in large.into_iter().chain(small) {
            e.free(p);
        }
        // (an out-of-memory error may have ended the transaction)
        e.exec(db, "ROLLBACK");
    }
    assert_eq!(e.exec(db, WORDS), 0, "insert");
    format!("answers={answers} afterwards={}", e.text(db, query))
}

/// Reading statements with little memory left: right or NOMEM, no panic, and
/// right again once there is memory.
fn full_memory_statements<E: Engine>(e: &mut E) -> String {
    let db = e.open();
    let setup = "CREATE TABLE t(a INTEGER PRIMARY KEY, b TEXT, c); WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i<2000) INSERT INTO t SELECT i, printf('%05d-%.*c', i*7919%2003, i%90, 'x'), i%17 FROM c;";
    assert_eq!(e.exec(db, setup), 0, "setup");
    let deep = format!("SELECT {}1{}", "1+(".repeat(900), ")".repeat(900));
    let nested = format!("SELECT {}7{}", "(SELECT ".repeat(60), ")".repeat(60));
    let queries: Vec<String> = [
        "SELECT sum(length(b)) FROM (SELECT b FROM t ORDER BY b DESC LIMIT 500)",
        "SELECT group_concat(n) FROM (SELECT count(*) n FROM t GROUP BY c ORDER BY c)",
        "SELECT length(json_group_array(json_object('k',b,'v',c))) FROM t",
        "SELECT json_extract('{\"a\":[1,2,{\"b\":[3,4]}]}','$.a[2].b[1]')",
        "SELECT length(group_concat(b,'')) FROM t",
        "SELECT count(*) FROM t x JOIN t y ON x.b=y.b WHERE x.c>3",
        "SELECT printf('%.20f|%s|%!.15g', 1.5, 'abc', 2.25)",
        "SELECT count(DISTINCT substr(b,1,4)) FROM t",
        "SELECT sum(s) FROM (SELECT sum(c) OVER (ORDER BY a ROWS 3 PRECEDING) s FROM t)",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([deep, nested])
    .collect();
    let right: Vec<String> = queries.iter().map(|q| e.text(db, q)).collect();
    let (mut large, mut small) = take_all(e);
    for left in 0..90 {
        for (q, want) in queries.iter().zip(&right) {
            match catch_unwind(AssertUnwindSafe(|| e.text(db, q))) {
                Ok(s) if s == *want || s == "err(7)" => {}
                Ok(s) => return format!("wrong with {left} blocks left: {s} for {:.60}", q),
                Err(p) => {
                    return format!(
                        "PANIC with {left} blocks left: {} for {:.60}",
                        panic_text(p.as_ref()),
                        q
                    )
                }
            }
        }
        if let Some(p) = small.pop().or_else(|| large.pop()) {
            e.free(p);
        }
    }
    for p in large.into_iter().chain(small) {
        e.free(p);
    }
    let again: Vec<String> = queries.iter().map(|q| e.text(db, q)).collect();
    format!(
        "right_or_nomem=true right_afterwards={} close={}",
        again == right,
        e.close(db)
    )
}

/// The same work in 40 instances, one after the other: each finds the memory
/// of the one before. Between them, instances that leave other bytes there.
fn instances_in_turn<E: Engine>() -> String {
    let mut hashes = Vec::new();
    for round in 0..40u64 {
        let mut e = E::new();
        let db = e.open();
        if round % 3 == 1 {
            // (over 4 MB is not kept for the next instance)
            let n = if round % 2 == 0 { 1_500_000 } else { 5_000_000 };
            let p = e.malloc(n).expect("malloc");
            e.write(p, &vec![0xa5; n as usize]);
            e.free(p);
            assert_eq!(
                e.exec(
                    db,
                    "CREATE TABLE junk(a); INSERT INTO junk VALUES(hex(zeroblob(200000)))"
                ),
                0
            );
        } else {
            let mut r = Rng(3);
            assert_eq!(
                e.exec(db, "CREATE TABLE t(a INTEGER PRIMARY KEY, b); CREATE INDEX i ON t(b); CREATE VIRTUAL TABLE f USING fts5(x)"),
                0
            );
            for i in 0..300 {
                let sql = match r.below(4) {
                    0 => format!("DELETE FROM t WHERE a%7={}", r.below(7)),
                    1 => format!("UPDATE t SET b=b||'{i}' WHERE a%5={}", r.below(5)),
                    2 => format!("INSERT INTO f VALUES('word{} common {i}')", r.below(50)),
                    _ => format!(
                        "INSERT INTO t(b) VALUES(printf('%.*c',{},'q'))",
                        r.below(6000)
                    ),
                };
                assert_eq!(e.exec(db, &sql), 0, "{sql}");
            }
            hashes.push(fnv(&e.serialize(db)));
        }
        assert_eq!(e.close(db), 0, "close");
    }
    format!(
        "database={:016x} same_in_all={}",
        hashes[0],
        hashes.iter().all(|h| *h == hashes[0])
    )
}

fn hyperbolic<E: Engine>(e: &mut E) -> String {
    let db = e.open();
    [
        "SELECT acosh(1e308)",
        "SELECT asinh(1e308)",
        "SELECT asinh(-1e308)",
        "SELECT acosh(1.0000000001)",
        "SELECT acosh(1.000001)",
        "SELECT acosh(2)",
        "SELECT asinh(0.5)",
        "SELECT asinh(-1e-9)",
        "SELECT atanh(0.5)",
    ]
    .iter()
    .map(|q| e.text(db, q))
    .collect::<Vec<_>>()
    .join(" ")
}

fn run<E: Engine>(case: &str) -> String {
    if case == "instances_in_turn" {
        return instances_in_turn::<E>();
    }
    let mut engine = E::new();
    let e = &mut engine;
    match case {
        "version" => {
            let db = e.open();
            e.text(db, "SELECT sqlite_source_id()")
        }
        "realloc_contents" => realloc_contents(e),
        "random_blocks" => random_blocks(e),
        "malloc_limits" => malloc_limits(e),
        "shrink_large_block_near_4gib" => shrink_large(e, 1_500_000_000),
        "control_shrink_large_block_with_room" => shrink_large(e, 1_000),
        "freed_small_blocks_then_one_large" => freed_small_blocks(e, "one_large_block"),
        "freed_small_blocks_then_other_size" => freed_small_blocks(e, "other_size"),
        "control_freed_small_blocks_then_same_size" => freed_small_blocks(e, "same_size"),
        "full_memory_fts3_prefix_query" => full_memory_fts3(e),
        "full_memory_statements" => full_memory_statements(e),
        "asinh_acosh" => hyperbolic(e),
        _ => {
            eprintln!("unknown case {case}");
            std::process::exit(2);
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (engine, case) = (a[1].as_str(), a[2].as_str());
    let r = match engine {
        "orig" => run::<Orig>(case),
        _ => match catch_unwind(|| run::<Ox>(case)) {
            Ok(s) => s,
            Err(p) => format!("PANIC {}", panic_text(p.as_ref())),
        },
    };
    println!("{r}");
}
