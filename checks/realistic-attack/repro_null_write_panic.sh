#!/usr/bin/env bash
# Standalone CI repro for unchecked NULL-pointer writes in ox-sqlite / ox-rusqlite safe API wrappers.
# Exits 1 while the panic bug exists (or while deserialize under hard_heap_limit64(4096) does not
# cleanly return SQLITE_NOMEM (7)); exits 0 once no case panics and case 4 returns ERR(7).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)

if [ -d "$root/build/ox-src/.git" ]; then
  oxsrc="$root/build/ox-src"
else
  oxsrc=$("$root/ci/fetch_ox_src.sh")
fi
. "$root/ci/versions.env"
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR")
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
if [ ! -f "$root/build/orig/libsqlite3_orig.a" ]; then
  "$root/ci/build_orig.sh"
fi

work=$(mktemp -d)
cleanup() {
  chmod -R u+rwX "$work" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

mkdir -p "$work/src"
cat >"$work/Cargo.toml" <<EOF
[package]
name = "repro-null-write-panic"
version = "0.1.0"
edition = "2021"

[workspace]

[dependencies]
ox-sqlite = { path = "$ox_crate" }
ox-rusqlite = { path = "$ox_rusqlite" }
EOF

cat >"$work/build.rs" <<'EOF'
fn main() {
    println!("cargo:rerun-if-env-changed=QA_ORIG_LIB_DIR");
    let dir = std::env::var("QA_ORIG_LIB_DIR")
        .expect("QA_ORIG_LIB_DIR must be set to directory containing libsqlite3_orig.a");
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=static=sqlite3_orig");
    println!("cargo:rustc-link-lib=pthread");
    println!("cargo:rustc-link-lib=dl");
    println!("cargo:rustc-link-lib=m");
}
EOF

cat >"$work/src/main.rs" <<'EOF'
use std::cell::RefCell;
use std::ffi::c_void;
use std::os::raw::{c_char, c_int};
use std::panic::{catch_unwind, set_hook, AssertUnwindSafe};
use std::ptr;
use std::slice;
use std::thread;

use ox_rusqlite::Connection;
use ox_sqlite::{DeserializeFlags, Library, OpenFlags, Step};

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
const SQLITE_OPEN_READWRITE: c_int = 0x0000_0002;
const SQLITE_OPEN_CREATE: c_int = 0x0000_0004;
const SQLITE_DESERIALIZE_READONLY_C: u32 = 4;
const SQLITE_TRANSIENT: isize = -1;
const SIZE_60_MIB: usize = 60 * 1024 * 1024;

#[repr(C)]
struct CSqlite3 {
    _p: [u8; 0],
}
#[repr(C)]
struct CSqlite3Stmt {
    _p: [u8; 0],
}

extern "C" {
    fn sqlite3_open_v2(f: *const c_char, db: *mut *mut CSqlite3, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close_v2(db: *mut CSqlite3) -> c_int;
    fn sqlite3_prepare_v2(db: *mut CSqlite3, sql: *const c_char, n: c_int, stmt: *mut *mut CSqlite3Stmt, tail: *mut *const c_char) -> c_int;
    fn sqlite3_step(stmt: *mut CSqlite3Stmt) -> c_int;
    fn sqlite3_finalize(stmt: *mut CSqlite3Stmt) -> c_int;
    fn sqlite3_column_int64(stmt: *mut CSqlite3Stmt, col: c_int) -> i64;
    fn sqlite3_bind_blob(stmt: *mut CSqlite3Stmt, idx: c_int, p: *const c_void, n: c_int, dtor: isize) -> c_int;
    fn sqlite3_bind_text(stmt: *mut CSqlite3Stmt, idx: c_int, p: *const c_char, n: c_int, dtor: isize) -> c_int;
    fn sqlite3_hard_heap_limit64(n: i64) -> i64;
    fn sqlite3_serialize(db: *mut CSqlite3, schema: *const c_char, sz: *mut i64, flags: u32) -> *mut u8;
    fn sqlite3_deserialize(db: *mut CSqlite3, schema: *const c_char, data: *mut u8, sz_db: i64, sz_buf: i64, flags: u32) -> c_int;
    fn sqlite3_free(p: *mut c_void);
}

thread_local! {
    static LAST_PANIC: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn clean_loc(file: &str, line: u32, col: u32) -> String {
    for marker in ["ox-sqlite/", "ox-rusqlite/"] {
        if let Some(pos) = file.find(marker) {
            return format!("{}:{line}:{col}", &file[pos..]);
        }
    }
    format!("{file}:{line}:{col}")
}

fn run_catch<F: FnOnce() -> String>(f: F) -> Result<String, String> {
    LAST_PANIC.with(|c| *c.borrow_mut() = None);
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(s) => Ok(s),
        Err(p) => {
            let captured = LAST_PANIC.with(|c| c.borrow_mut().take());
            if let Some(s) = captured {
                Err(s)
            } else if let Some(s) = p.downcast_ref::<&str>() {
                Err((*s).to_string())
            } else if let Some(s) = p.downcast_ref::<String>() {
                Err(s.clone())
            } else {
                Err("non-string panic".to_string())
            }
        }
    }
}

fn c_exec_len(db: *mut CSqlite3, sql: &str) -> String {
    let mut st: *mut CSqlite3Stmt = ptr::null_mut();
    let rc = unsafe { sqlite3_prepare_v2(db, sql.as_ptr() as *const c_char, sql.len() as c_int, &mut st, ptr::null_mut()) };
    if rc != SQLITE_OK || st.is_null() {
        return format!("prep_err={rc}");
    }
    let s = unsafe { sqlite3_step(st) };
    let out = if s == SQLITE_ROW {
        unsafe { sqlite3_column_int64(st, 0) }.to_string()
    } else {
        format!("step={s}")
    };
    unsafe { sqlite3_finalize(st); }
    out
}

fn c_exec_ddl(db: *mut CSqlite3, sql: &str) {
    let mut st: *mut CSqlite3Stmt = ptr::null_mut();
    let rc = unsafe { sqlite3_prepare_v2(db, sql.as_ptr() as *const c_char, sql.len() as c_int, &mut st, ptr::null_mut()) };
    assert_eq!(rc, SQLITE_OK);
    let _ = unsafe { sqlite3_step(st) };
    unsafe { sqlite3_finalize(st); }
}

fn ox_exec_ddl(lib: &mut Library<'static>, db: ox_sqlite::Handle<ox_sqlite::sqlite3>, sql: &[u8]) {
    let (st, _) = lib.sqlite3_prepare_v2(db, Some(sql)).unwrap();
    let st = st.unwrap();
    let _ = lib.sqlite3_step(st);
    let _ = lib.sqlite3_finalize(st);
}

fn ox_query_len(lib: &mut Library<'static>, db: ox_sqlite::Handle<ox_sqlite::sqlite3>, sql: &[u8]) -> String {
    let Ok((Some(st), _)) = lib.sqlite3_prepare_v2(db, Some(sql)) else {
        return "prep_err".to_string();
    };
    let out = match lib.sqlite3_step(st) {
        Ok(Step::Row) => lib.sqlite3_column_int64(st, 0).to_string(),
        Ok(Step::Done) => "done".to_string(),
        Err(e) => format!("ERR({})", e.extended_code),
    };
    let _ = lib.sqlite3_finalize(st);
    out
}

fn make_orig_db_bytes() -> Vec<u8> {
    unsafe {
        let mut db: *mut CSqlite3 = ptr::null_mut();
        assert_eq!(sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null()), SQLITE_OK);
        c_exec_ddl(db, "CREATE TABLE s(id INT PRIMARY KEY, t TEXT);");
        c_exec_ddl(db, "INSERT INTO s VALUES (1, 'hello');");
        let mut sz: i64 = 0;
        let p = sqlite3_serialize(db, c"main".as_ptr(), &mut sz, 0);
        assert!(!p.is_null() && sz > 0);
        let bytes = slice::from_raw_parts(p, sz as usize).to_vec();
        sqlite3_free(p as *mut c_void);
        sqlite3_close_v2(db);
        bytes
    }
}

fn run_all() -> i32 {
    let mut bug_found = false;
    let orig_db_bytes = make_orig_db_bytes();
    let blob60 = vec![0u8; SIZE_60_MIB];
    let txt60 = vec![b'a'; SIZE_60_MIB];
    let mut sql60 = Vec::with_capacity(SIZE_60_MIB + 18);
    sql60.extend_from_slice(b"SELECT length('");
    sql60.extend_from_slice(&txt60);
    sql60.extend_from_slice(b"');");

    let rw_create = OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0);

    // 1. ox_sqlite_bind_blob_60mb
    let o1 = unsafe {
        let mut db = ptr::null_mut();
        sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null());
        c_exec_ddl(db, "CREATE TABLE t(b BLOB);");
        let mut st = ptr::null_mut();
        sqlite3_prepare_v2(db, c"INSERT INTO t VALUES (?1);".as_ptr(), -1, &mut st, ptr::null_mut());
        let rc = sqlite3_bind_blob(st, 1, blob60.as_ptr() as *const c_void, blob60.len() as c_int, SQLITE_TRANSIENT);
        let s = if rc == SQLITE_OK { sqlite3_step(st) } else { -1 };
        sqlite3_finalize(st);
        let len = if rc == SQLITE_OK && s == SQLITE_DONE { c_exec_len(db, "SELECT length(b) FROM t;") } else { "skip".to_string() };
        sqlite3_close_v2(db);
        format!("rc={rc} step={s} len={len}")
    };
    let x1 = run_catch(|| {
        let mut lib = Library::new();
        let db = lib.sqlite3_open_v2(":memory:", rw_create, None).unwrap();
        ox_exec_ddl(&mut lib, db, b"CREATE TABLE t(b BLOB);");
        let (st, _) = lib.sqlite3_prepare_v2(db, Some(b"INSERT INTO t VALUES (?1);")).unwrap();
        let st = st.unwrap();
        let r = lib.sqlite3_bind_blob(st, 1, Some(&blob60));
        let out = match r {
            Ok(()) => {
                let s = match lib.sqlite3_step(st) { Ok(Step::Done) => SQLITE_DONE, Ok(Step::Row) => SQLITE_ROW, Err(e) => e.extended_code };
                let _ = lib.sqlite3_finalize(st);
                let len = ox_query_len(&mut lib, db, b"SELECT length(b) FROM t;");
                format!("rc=0 step={s} len={len}")
            }
            Err(e) => {
                let _ = lib.sqlite3_finalize(st);
                format!("ERR({})", e.extended_code)
            }
        };
        let _ = lib.sqlite3_close_v2(db);
        out
    });
    match &x1 {
        Ok(s) => println!("case=ox_sqlite_bind_blob_60mb orig=\"{o1}\" ox=\"{s}\""),
        Err(p) => { bug_found = true; println!("case=ox_sqlite_bind_blob_60mb orig=\"{o1}\" ox=\"PANIC: {p}\""); }
    }

    // 2. ox_sqlite_bind_text_60mb
    let o2 = unsafe {
        let mut db = ptr::null_mut();
        sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null());
        c_exec_ddl(db, "CREATE TABLE t(s TEXT);");
        let mut st = ptr::null_mut();
        sqlite3_prepare_v2(db, c"INSERT INTO t VALUES (?1);".as_ptr(), -1, &mut st, ptr::null_mut());
        let rc = sqlite3_bind_text(st, 1, txt60.as_ptr() as *const c_char, txt60.len() as c_int, SQLITE_TRANSIENT);
        let s = if rc == SQLITE_OK { sqlite3_step(st) } else { -1 };
        sqlite3_finalize(st);
        let len = if rc == SQLITE_OK && s == SQLITE_DONE { c_exec_len(db, "SELECT length(s) FROM t;") } else { "skip".to_string() };
        sqlite3_close_v2(db);
        format!("rc={rc} step={s} len={len}")
    };
    let x2 = run_catch(|| {
        let mut lib = Library::new();
        let db = lib.sqlite3_open_v2(":memory:", rw_create, None).unwrap();
        ox_exec_ddl(&mut lib, db, b"CREATE TABLE t(s TEXT);");
        let (st, _) = lib.sqlite3_prepare_v2(db, Some(b"INSERT INTO t VALUES (?1);")).unwrap();
        let st = st.unwrap();
        let r = lib.sqlite3_bind_text(st, 1, Some(&txt60));
        let out = match r {
            Ok(()) => {
                let s = match lib.sqlite3_step(st) { Ok(Step::Done) => SQLITE_DONE, Ok(Step::Row) => SQLITE_ROW, Err(e) => e.extended_code };
                let _ = lib.sqlite3_finalize(st);
                let len = ox_query_len(&mut lib, db, b"SELECT length(s) FROM t;");
                format!("rc=0 step={s} len={len}")
            }
            Err(e) => {
                let _ = lib.sqlite3_finalize(st);
                format!("ERR({})", e.extended_code)
            }
        };
        let _ = lib.sqlite3_close_v2(db);
        out
    });
    match &x2 {
        Ok(s) => println!("case=ox_sqlite_bind_text_60mb orig=\"{o2}\" ox=\"{s}\""),
        Err(p) => { bug_found = true; println!("case=ox_sqlite_bind_text_60mb orig=\"{o2}\" ox=\"PANIC: {p}\""); }
    }

    // 3. ox_sqlite_prepare_v2_60mb
    let o3 = unsafe {
        let mut db = ptr::null_mut();
        sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null());
        let mut st = ptr::null_mut();
        let rc = sqlite3_prepare_v2(db, sql60.as_ptr() as *const c_char, sql60.len() as c_int, &mut st, ptr::null_mut());
        let out = if rc == SQLITE_OK && !st.is_null() {
            let s = sqlite3_step(st);
            let len = if s == SQLITE_ROW { sqlite3_column_int64(st, 0).to_string() } else { "none".to_string() };
            sqlite3_finalize(st);
            format!("rc={rc} step={s} len={len}")
        } else {
            if !st.is_null() { sqlite3_finalize(st); }
            format!("rc={rc}")
        };
        sqlite3_close_v2(db);
        out
    };
    let x3 = run_catch(|| {
        let mut lib = Library::new();
        let db = lib.sqlite3_open_v2(":memory:", rw_create, None).unwrap();
        let r = lib.sqlite3_prepare_v2(db, Some(&sql60));
        let out = match r {
            Ok((Some(st), _)) => {
                let (s, len) = match lib.sqlite3_step(st) {
                    Ok(Step::Row) => (SQLITE_ROW, lib.sqlite3_column_int64(st, 0).to_string()),
                    Ok(Step::Done) => (SQLITE_DONE, "none".to_string()),
                    Err(e) => (e.extended_code, "err".to_string()),
                };
                let _ = lib.sqlite3_finalize(st);
                format!("rc=0 step={s} len={len}")
            }
            Ok((None, _)) => "rc=0 stmt=none".to_string(),
            Err(e) => format!("ERR({})", e.extended_code),
        };
        let _ = lib.sqlite3_close_v2(db);
        out
    });
    match &x3 {
        Ok(s) => println!("case=ox_sqlite_prepare_v2_60mb orig=\"{o3}\" ox=\"{s}\""),
        Err(p) => { bug_found = true; println!("case=ox_sqlite_prepare_v2_60mb orig=\"{o3}\" ox=\"PANIC: {p}\""); }
    }

    // 4. ox_sqlite_deserialize_8kb_hard_heap_limit_4096
    let o4 = unsafe {
        let mut db = ptr::null_mut();
        sqlite3_open_v2(c":memory:".as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, ptr::null());
        let mut buf = orig_db_bytes.clone();
        sqlite3_hard_heap_limit64(4096);
        let rc = sqlite3_deserialize(
            db,
            c"main".as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as i64,
            buf.len() as i64,
            SQLITE_DESERIALIZE_READONLY_C,
        );
        sqlite3_hard_heap_limit64(0);
        sqlite3_close_v2(db);
        format!("rc={rc}")
    };
    let x4 = run_catch(|| {
        let mut lib = Library::new();
        let db = lib.sqlite3_open_v2(":memory:", rw_create, None).unwrap();
        let mut buf = orig_db_bytes.clone();
        lib.sqlite3_hard_heap_limit64(4096);
        let r = lib.sqlite3_deserialize(
            db,
            Some("main"),
            Some(&mut buf),
            orig_db_bytes.len() as i64,
            DeserializeFlags::SQLITE_DESERIALIZE_READONLY,
        );
        lib.sqlite3_hard_heap_limit64(0);
        let _ = lib.sqlite3_close_v2(db);
        match r {
            Ok(()) => "OK".to_string(),
            Err(e) => format!("ERR({})", e.extended_code),
        }
    });
    match &x4 {
        Ok(s) if s == "ERR(7)" => println!("case=ox_sqlite_deserialize_8kb_hard_heap_limit_4096 db_bytes={} orig=\"{o4}\" ox=\"{s}\"", orig_db_bytes.len()),
        Ok(s) => {
            bug_found = true;
            println!("case=ox_sqlite_deserialize_8kb_hard_heap_limit_4096 db_bytes={} orig=\"{o4}\" ox=\"{s}\"", orig_db_bytes.len());
        }
        Err(p) => {
            bug_found = true;
            println!("case=ox_sqlite_deserialize_8kb_hard_heap_limit_4096 db_bytes={} orig=\"{o4}\" ox=\"PANIC: {p}\"", orig_db_bytes.len());
        }
    }

    // 5. ox_rusqlite_execute_60mb_blob
    let x5 = run_catch(|| {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE b(x BLOB);").unwrap();
        let big = vec![0u8; 60_000_000];
        match conn.execute("INSERT INTO b VALUES (?1)", [&big]) {
            Ok(n) => format!("OK(rows={n})"),
            Err(e) => format!("ERR({e})"),
        }
    });
    match &x5 {
        Ok(s) => println!("case=ox_rusqlite_execute_60mb_blob orig=\"n/a (safe Rust wrapper)\" ox=\"{s}\""),
        Err(p) => { bug_found = true; println!("case=ox_rusqlite_execute_60mb_blob orig=\"n/a (safe Rust wrapper)\" ox=\"PANIC: {p}\""); }
    }

    if bug_found {
        println!("REPRO_RESULT=BUG_PRESENT");
        1
    } else {
        println!("REPRO_RESULT=FIXED");
        0
    }
}

fn main() {
    set_hook(Box::new(|info| {
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic".to_string()
        };
        let loc = info
            .location()
            .map(|l| clean_loc(l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        LAST_PANIC.with(|c| *c.borrow_mut() = Some(format!("{msg} ({loc})")));
    }));

    let h = thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(run_all)
        .unwrap();
    let code = h.join().unwrap();
    std::process::exit(code);
}
EOF

target_dir="$root/build/repro-null-write-target"
if ! QA_ORIG_LIB_DIR="$root/build/orig" CARGO_TARGET_DIR="$target_dir" \
  cargo build --release --manifest-path "$work/Cargo.toml" >"$work/build.log" 2>&1; then
  cat "$work/build.log"
  exit 2
fi
"$target_dir/release/repro-null-write-panic"
