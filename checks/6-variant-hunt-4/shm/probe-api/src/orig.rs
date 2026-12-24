//! The original, through its C API; files are opened with the VFS "unix" by
//! name (the library's default is "unix-excl"; ox-sqlite's default stands for
//! "unix" inside the process).
use crate::{Con, Engine};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::ptr;

type P = *mut c_void;
type S = *const c_char;

extern "C" {
    fn sqlite3_config(op: c_int, ...) -> c_int;
    fn sqlite3_open_v2(f: S, db: *mut P, flags: c_int, vfs: S) -> c_int;
    fn sqlite3_close(db: P) -> c_int;
    fn sqlite3_exec(db: P, sql: S, cb: *const c_void, arg: P, err: *mut *mut c_char) -> c_int;
    fn sqlite3_prepare_v2(db: P, sql: S, n: c_int, st: *mut P, tail: *mut S) -> c_int;
    fn sqlite3_step(st: P) -> c_int;
    fn sqlite3_finalize(st: P) -> c_int;
    fn sqlite3_column_text(st: P, i: c_int) -> S;
    fn sqlite3_file_control(db: P, name: S, op: c_int, arg: P) -> c_int;
    fn sqlite3_wal_checkpoint_v2(
        db: P,
        name: S,
        mode: c_int,
        log: *mut c_int,
        copied: *mut c_int,
    ) -> c_int;
    fn sqlite3_snapshot_get(db: P, name: S, out: *mut P) -> c_int;
    fn sqlite3_snapshot_open(db: P, name: S, snap: P) -> c_int;
    fn sqlite3_snapshot_recover(db: P, name: S) -> c_int;
}

const MAIN: &CStr = c"main";

pub struct Orig {
    dbs: Vec<P>,
    snaps: Vec<P>,
}

impl Orig {
    pub fn new() -> Orig {
        Orig {
            dbs: Vec::new(),
            snaps: Vec::new(),
        }
    }
}

impl Engine for Orig {
    fn single_thread(&mut self) -> i32 {
        unsafe { sqlite3_config(1) }
    }
    fn open(&mut self, _lib: usize, path: &str) -> Con {
        let f = CString::new(path).unwrap();
        let mut db: P = ptr::null_mut();
        // SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE
        let rc = unsafe { sqlite3_open_v2(f.as_ptr(), &mut db, 6, c"unix".as_ptr()) };
        assert_eq!(rc, 0, "open");
        self.dbs.push(db);
        self.snaps.push(ptr::null_mut());
        self.dbs.len() - 1
    }
    fn close(&mut self, c: Con) -> i32 {
        unsafe { sqlite3_close(self.dbs[c]) }
    }
    fn exec(&mut self, c: Con, sql: &str) -> i32 {
        let s = CString::new(sql).unwrap();
        unsafe {
            sqlite3_exec(
                self.dbs[c],
                s.as_ptr(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        }
    }
    fn get(&mut self, c: Con, sql: &str) -> String {
        let s = CString::new(sql).unwrap();
        let mut st: P = ptr::null_mut();
        unsafe {
            let rc = sqlite3_prepare_v2(self.dbs[c], s.as_ptr(), -1, &mut st, ptr::null_mut());
            if rc != 0 {
                return format!("err {rc}");
            }
            let out = match sqlite3_step(st) {
                100 => {
                    let t = sqlite3_column_text(st, 0);
                    if t.is_null() {
                        "NULL".to_string()
                    } else {
                        CStr::from_ptr(t).to_string_lossy().into_owned()
                    }
                }
                101 => "no row".to_string(),
                rc => format!("err {rc}"),
            };
            sqlite3_finalize(st);
            out
        }
    }
    fn control(&mut self, c: Con, op: i32, value: i32) -> (i32, i32) {
        let mut v: c_int = value;
        let p: *mut c_int = &mut v;
        let rc = unsafe { sqlite3_file_control(self.dbs[c], MAIN.as_ptr(), op, p.cast()) };
        (rc, v)
    }
    fn checkpoint(&mut self, c: Con, mode: i32) -> String {
        let (mut log, mut copied): (c_int, c_int) = (-9, -9);
        let rc = unsafe {
            sqlite3_wal_checkpoint_v2(self.dbs[c], MAIN.as_ptr(), mode, &mut log, &mut copied)
        };
        // (ox-sqlite's result has no numbers beside an error)
        if rc == 0 {
            format!("{log}/{copied}")
        } else {
            format!("err {rc}")
        }
    }
    fn snapshot(&mut self, c: Con) -> i32 {
        let mut s: P = ptr::null_mut();
        let rc = unsafe { sqlite3_snapshot_get(self.dbs[c], MAIN.as_ptr(), &mut s) };
        self.snaps[c] = s;
        rc
    }
    fn snapshot_open(&mut self, c: Con) -> i32 {
        assert!(!self.snaps[c].is_null(), "no snapshot");
        unsafe { sqlite3_snapshot_open(self.dbs[c], MAIN.as_ptr(), self.snaps[c]) }
    }
    fn snapshot_recover(&mut self, c: Con) -> i32 {
        unsafe { sqlite3_snapshot_recover(self.dbs[c], MAIN.as_ptr()) }
    }
}
