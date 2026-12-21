use std::env;
use std::ffi::{CStr, CString};
use std::fs;
use std::os::raw::{c_char, c_int};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::ptr;
use std::slice;
use std::thread;
use std::time::Instant;

use ox_sqlite::{
    sqlite3, Datatype, Error as OxError, Handle, Library, OpenFlags, ResultCode, Step,
};

const SQLITE_NOMEM: i32 = 7;
const SQLITE_IOERR_NOMEM: i32 = 3082; // SQLITE_IOERR | (12 << 8)
const LEAK_TOLERANCE_BYTES: i64 = 65536;

#[derive(Clone, Debug, PartialEq, Eq)]
struct DbError {
    code: i32,
    ext_code: i32,
    message: String,
}

fn is_nomem(e: &DbError) -> bool {
    e.code == SQLITE_NOMEM
        || e.ext_code == SQLITE_NOMEM
        || e.ext_code == SQLITE_IOERR_NOMEM
        || (e.ext_code & 0xff) == SQLITE_NOMEM
}

fn remove_db_files(base: &Path) {
    let _ = fs::remove_file(base);
    for suf in ["-wal", "-shm", "-journal"] {
        let mut p = base.as_os_str().to_os_string();
        p.push(suf);
        let _ = fs::remove_file(&p);
    }
}

fn fmt_panic(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

// ---------- Original SQLite C backend ----------

mod orig {
    use super::*;

    #[repr(C)]
    struct CSqlite3 {
        _private: [u8; 0],
    }

    #[repr(C)]
    struct CSqlite3Stmt {
        _private: [u8; 0],
    }

    const SQLITE_OK: c_int = 0;
    const SQLITE_ROW: c_int = 100;
    const SQLITE_DONE: c_int = 101;
    const SQLITE_NULL: c_int = 5;
    const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;
    const SQLITE_OPEN_READWRITE: c_int = 0x0000_0002;
    const SQLITE_OPEN_CREATE: c_int = 0x0000_0004;

    extern "C" {
        fn sqlite3_open_v2(
            filename: *const c_char,
            pp_db: *mut *mut CSqlite3,
            flags: c_int,
            z_vfs: *const c_char,
        ) -> c_int;
        fn sqlite3_close_v2(db: *mut CSqlite3) -> c_int;
        fn sqlite3_prepare_v2(
            db: *mut CSqlite3,
            z_sql: *const c_char,
            n_byte: c_int,
            pp_stmt: *mut *mut CSqlite3Stmt,
            pz_tail: *mut *const c_char,
        ) -> c_int;
        fn sqlite3_step(stmt: *mut CSqlite3Stmt) -> c_int;
        fn sqlite3_finalize(stmt: *mut CSqlite3Stmt) -> c_int;
        fn sqlite3_column_count(stmt: *mut CSqlite3Stmt) -> c_int;
        fn sqlite3_column_type(stmt: *mut CSqlite3Stmt, i_col: c_int) -> c_int;
        fn sqlite3_column_text(stmt: *mut CSqlite3Stmt, i_col: c_int) -> *const u8;
        fn sqlite3_column_bytes(stmt: *mut CSqlite3Stmt, i_col: c_int) -> c_int;
        fn sqlite3_errmsg(db: *mut CSqlite3) -> *const c_char;
        fn sqlite3_errcode(db: *mut CSqlite3) -> c_int;
        fn sqlite3_extended_errcode(db: *mut CSqlite3) -> c_int;
        fn sqlite3_errstr(rc: c_int) -> *const c_char;
        fn sqlite3_hard_heap_limit64(n: i64) -> i64;
    }

    pub fn set_hard_heap_limit(n: i64) -> i64 {
        unsafe { sqlite3_hard_heap_limit64(n) }
    }

    unsafe fn c_str_to_string(p: *const c_char) -> Option<String> {
        if p.is_null() {
            None
        } else {
            Some(CStr::from_ptr(p).to_string_lossy().into_owned())
        }
    }

    unsafe fn err_from_db(db: *mut CSqlite3, fallback_rc: c_int) -> DbError {
        let code = if !db.is_null() {
            sqlite3_errcode(db)
        } else {
            fallback_rc & 0xff
        };
        let ext_code = if !db.is_null() {
            sqlite3_extended_errcode(db)
        } else {
            fallback_rc
        };
        let message = if !db.is_null() {
            c_str_to_string(sqlite3_errmsg(db))
        } else {
            None
        }
        .or_else(|| c_str_to_string(sqlite3_errstr(fallback_rc)))
        .unwrap_or_else(|| format!("error {fallback_rc}"));
        DbError {
            code,
            ext_code,
            message,
        }
    }

    pub struct OrigEngine {
        db: *mut CSqlite3,
    }

    impl OrigEngine {
        pub fn open(path: &str, readonly: bool) -> Result<Self, DbError> {
            let cpath = CString::new(path).map_err(|_| DbError {
                code: 1,
                ext_code: 1,
                message: "NUL in path".to_string(),
            })?;
            let flags = if readonly {
                SQLITE_OPEN_READONLY
            } else {
                SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE
            };
            let mut db: *mut CSqlite3 = ptr::null_mut();
            let rc = unsafe { sqlite3_open_v2(cpath.as_ptr(), &mut db, flags, ptr::null()) };
            if rc != SQLITE_OK {
                let err = unsafe { err_from_db(db, rc) };
                if !db.is_null() {
                    unsafe {
                        sqlite3_close_v2(db);
                    }
                }
                return Err(err);
            }
            Ok(Self { db })
        }

        fn prepare<'s>(
            &mut self,
            sql: &'s [u8],
        ) -> Result<(Option<*mut CSqlite3Stmt>, &'s [u8]), DbError> {
            if sql.is_empty() {
                return Ok((None, &[]));
            }
            let n_byte = c_int::try_from(sql.len()).map_err(|_| DbError {
                code: 18,
                ext_code: 18,
                message: "SQL too large".to_string(),
            })?;
            let mut stmt: *mut CSqlite3Stmt = ptr::null_mut();
            let mut pz_tail: *const c_char = ptr::null();
            let rc = unsafe {
                sqlite3_prepare_v2(
                    self.db,
                    sql.as_ptr() as *const c_char,
                    n_byte,
                    &mut stmt,
                    &mut pz_tail,
                )
            };
            if rc != SQLITE_OK {
                let err = unsafe { err_from_db(self.db, rc) };
                if !stmt.is_null() {
                    unsafe {
                        sqlite3_finalize(stmt);
                    }
                }
                return Err(err);
            }
            let offset = if pz_tail.is_null() {
                sql.len()
            } else {
                let base = sql.as_ptr() as usize;
                let tail = pz_tail as usize;
                tail.saturating_sub(base).min(sql.len())
            };
            let rest = &sql[offset..];
            if stmt.is_null() {
                Ok((None, rest))
            } else {
                Ok((Some(stmt), rest))
            }
        }

        pub fn exec(&mut self, sql: &str) -> Result<Vec<String>, DbError> {
            let mut lines = Vec::new();
            let mut rest = sql.as_bytes();
            while !rest.is_empty() && !rest.iter().all(|b| b.is_ascii_whitespace()) {
                let (stmt_opt, tail) = self.prepare(rest)?;
                if let Some(stmt) = stmt_opt {
                    let n_cols = unsafe { sqlite3_column_count(stmt) }.max(0) as usize;
                    let mut step_err = None;
                    loop {
                        let rc = unsafe { sqlite3_step(stmt) };
                        match rc {
                            SQLITE_ROW => {
                                let mut row = String::new();
                                for i in 0..n_cols {
                                    if i > 0 {
                                        row.push('|');
                                    }
                                    let ci = i as c_int;
                                    let ty = unsafe { sqlite3_column_type(stmt, ci) };
                                    if ty == SQLITE_NULL {
                                        row.push_str("NULL");
                                    } else {
                                        let p = unsafe { sqlite3_column_text(stmt, ci) };
                                        let n = unsafe { sqlite3_column_bytes(stmt, ci) };
                                        if !p.is_null() && n > 0 {
                                            let b =
                                                unsafe { slice::from_raw_parts(p, n as usize) };
                                            row.push_str(&String::from_utf8_lossy(b));
                                        }
                                    }
                                }
                                lines.push(row);
                            }
                            SQLITE_DONE => break,
                            _ => {
                                step_err = Some(unsafe { err_from_db(self.db, rc) });
                                break;
                            }
                        }
                    }
                    let fin_rc = unsafe { sqlite3_finalize(stmt) };
                    if let Some(e) = step_err {
                        return Err(e);
                    }
                    if fin_rc != SQLITE_OK {
                        return Err(unsafe { err_from_db(self.db, fin_rc) });
                    }
                }
                if tail.len() >= rest.len() {
                    break;
                }
                rest = tail;
            }
            Ok(lines)
        }

        pub fn close(mut self) -> Result<(), DbError> {
            if self.db.is_null() {
                return Ok(());
            }
            let db = self.db;
            self.db = ptr::null_mut();
            let rc = unsafe { sqlite3_close_v2(db) };
            if rc != SQLITE_OK {
                return Err(DbError {
                    code: rc & 0xff,
                    ext_code: rc,
                    message: unsafe {
                        c_str_to_string(sqlite3_errstr(rc))
                            .unwrap_or_else(|| format!("error {rc}"))
                    },
                });
            }
            Ok(())
        }
    }

    impl Drop for OrigEngine {
        fn drop(&mut self) {
            if !self.db.is_null() {
                unsafe {
                    sqlite3_close_v2(self.db);
                }
                self.db = ptr::null_mut();
            }
        }
    }
}

// ---------- ox-sqlite safe Rust backend ----------

mod ox {
    use super::*;

    fn map_err(lib: &mut Library<'static>, err: OxError) -> DbError {
        let message = err.message.unwrap_or_else(|| {
            lib.sqlite3_errstr(ResultCode(err.code))
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("error {}", err.code))
        });
        DbError {
            code: err.code,
            ext_code: err.extended_code,
            message,
        }
    }

    pub struct OxInstance {
        lib: Library<'static>,
        db: Option<Handle<sqlite3>>,
    }

    impl OxInstance {
        pub fn new() -> Self {
            Self {
                lib: Library::new(),
                db: None,
            }
        }

        pub fn set_hard_heap_limit(&mut self, n: i64) -> i64 {
            self.lib.sqlite3_hard_heap_limit64(n)
        }

        pub fn memory_used(&mut self) -> i64 {
            self.lib.sqlite3_memory_used()
        }

        pub fn open(&mut self, path: &str, readonly: bool) -> Result<(), DbError> {
            let flags = if readonly {
                OpenFlags::SQLITE_OPEN_READONLY
            } else {
                OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0)
            };
            let db = self
                .lib
                .sqlite3_open_v2(path, flags, None)
                .map_err(|e| map_err(&mut self.lib, e))?;
            self.db = Some(db);
            Ok(())
        }

        pub fn exec(&mut self, sql: &str) -> Result<Vec<String>, DbError> {
            let db = self.db.expect("database is open");
            let mut lines = Vec::new();
            let mut rest = sql.as_bytes();
            while !rest.is_empty() && !rest.iter().all(|b| b.is_ascii_whitespace()) {
                let (stmt_opt, tail) = self
                    .lib
                    .sqlite3_prepare_v2(db, Some(rest))
                    .map_err(|e| map_err(&mut self.lib, e))?;
                if let Some(stmt) = stmt_opt {
                    let n_cols = self.lib.sqlite3_column_count(stmt).max(0) as usize;
                    let mut step_err = None;
                    loop {
                        match self.lib.sqlite3_step(stmt) {
                            Ok(Step::Row) => {
                                let mut row = String::new();
                                for i in 0..n_cols {
                                    if i > 0 {
                                        row.push('|');
                                    }
                                    let ci = i as i32;
                                    let dt = self.lib.sqlite3_column_type(stmt, ci);
                                    if dt == Datatype::SQLITE_NULL {
                                        row.push_str("NULL");
                                    } else if let Some(s) = self.lib.sqlite3_column_text(stmt, ci) {
                                        row.push_str(&s.to_string_lossy());
                                    }
                                }
                                lines.push(row);
                            }
                            Ok(Step::Done) => break,
                            Err(e) => {
                                step_err = Some(map_err(&mut self.lib, e));
                                break;
                            }
                        }
                    }
                    let fin_res = self
                        .lib
                        .sqlite3_finalize(stmt)
                        .map_err(|e| map_err(&mut self.lib, e));
                    if let Some(e) = step_err {
                        return Err(e);
                    }
                    fin_res?;
                }
                if tail.len() >= rest.len() {
                    break;
                }
                rest = tail;
            }
            Ok(lines)
        }

        pub fn close_db(&mut self) -> Result<(), DbError> {
            if let Some(db) = self.db.take() {
                self.lib
                    .sqlite3_close_v2(db)
                    .map_err(|e| map_err(&mut self.lib, e))?;
            }
            Ok(())
        }
    }

    impl Drop for OxInstance {
        fn drop(&mut self) {
            if !thread::panicking() {
                if let Some(db) = self.db.take() {
                    let _ = self.lib.sqlite3_close_v2(db);
                }
            }
        }
    }
}

fn save_finding(results_dir: &Path, name: &str, body: &str) {
    let dir = results_dir.join("findings");
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(dir.join(format!("{name}.log")), body);
}

fn insert_batch_sql(start: i64, end: i64) -> String {
    format!(
        "BEGIN;\n\
         WITH RECURSIVE c(n) AS (SELECT {start} UNION ALL SELECT n+1 FROM c WHERE n < {end})\n\
         INSERT INTO big SELECT n, printf('row_%06d', n),\n\
         printf('%08d_', n) || replace(hex(zeroblob(49144)), '00', printf('%02X', (n * 37 + 13) & 255)) || printf('_%08d', n)\n\
         FROM c;\n\
         COMMIT;\n"
    )
}

const SCALE_1G_SCHEMA: &str = "\
PRAGMA page_size=4096;\n\
PRAGMA journal_mode=DELETE;\n\
PRAGMA synchronous=OFF;\n\
CREATE TABLE big(id INTEGER PRIMARY KEY, tag TEXT, payload TEXT);\n\
CREATE INDEX idx_tag ON big(tag);\n";

const SCALE_1G_SUMMARY_SQL: &str = "\
PRAGMA page_count;\n\
SELECT count(*), sum(length(payload)) FROM big;\n\
SELECT id, tag, length(payload), substr(payload, 1, 20), substr(payload, -20)\n\
FROM big WHERE id IN (1, 100, 5000, 10400, 10480, 10485, 10490, 10500, 10900, 11000, 11180, 11185, 11200, 11500, 12000, 12150)\n\
ORDER BY id;\n";

const SCALE_2G_SUMMARY_SQL: &str = "\
PRAGMA page_count;\n\
SELECT count(*), sum(length(payload)) FROM big;\n\
SELECT id, tag, length(payload), substr(payload, 1, 20), substr(payload, -20)\n\
FROM big WHERE id IN (1, 10485, 11180, 20970, 22360, 23000)\n\
ORDER BY id;\n";

const SCALE_4G_SUMMARY_SQL: &str = "\
PRAGMA page_count;\n\
SELECT count(*), sum(length(payload)) FROM big;\n\
SELECT id, tag, length(payload), substr(payload, 1, 20), substr(payload, -20)\n\
FROM big WHERE id IN (1, 10485, 22360, 42000, 43690, 44600)\n\
ORDER BY id;\n";

fn scale_1g_churn_sql() -> String {
    format!(
        "BEGIN;\n\
         DELETE FROM big WHERE id BETWEEN 10450 AND 10600;\n\
         DELETE FROM big WHERE id BETWEEN 11050 AND 11200;\n\
         UPDATE big SET tag = tag || '_u' WHERE id % 500 = 0;\n\
         WITH RECURSIVE c(n) AS (SELECT 12001 UNION ALL SELECT n+1 FROM c WHERE n < 12150)\n\
         INSERT INTO big SELECT n, printf('row_%06d', n),\n\
         printf('%08d_', n) || replace(hex(zeroblob(49144)), '00', printf('%02X', (n * 37 + 13) & 255)) || printf('_%08d', n)\n\
         FROM c;\n\
         COMMIT;\n"
    )
}

fn mode_scale_1g(work_dir: &Path, results_dir: &Path) {
    let t0 = Instant::now();
    let orig_db = work_dir.join("orig_1g.db");
    let ox_db = work_dir.join("ox_1g.db");
    remove_db_files(&orig_db);
    remove_db_files(&ox_db);
    let orig_s = orig_db.to_string_lossy().into_owned();
    let ox_s = ox_db.to_string_lossy().into_owned();

    let mut tsv = String::from("stage\tverdict\torig_info\tox_info\n");
    let mut hard_fail = 0usize;

    // Build orig 1.2 GB DB
    let mut orig_eng = orig::OrigEngine::open(&orig_s, false).expect("orig open 1g");
    orig_eng.exec(SCALE_1G_SCHEMA).expect("orig schema 1g");
    for batch in 0..60i64 {
        let s = batch * 200 + 1;
        let e = s + 199;
        orig_eng.exec(&insert_batch_sql(s, e)).expect("orig insert 1g");
    }
    let orig_pre_size = fs::metadata(&orig_db).map(|m| m.len()).unwrap_or(0);
    let orig_pre = orig_eng.exec(SCALE_1G_SUMMARY_SQL).expect("orig pre summary");
    orig_eng.exec(&scale_1g_churn_sql()).expect("orig churn 1g");
    let orig_ic = orig_eng.exec("PRAGMA integrity_check;").expect("orig ic 1g");
    let orig_post = orig_eng.exec(SCALE_1G_SUMMARY_SQL).expect("orig post summary");
    orig_eng.close().expect("orig close 1g");
    let orig_post_size = fs::metadata(&orig_db).map(|m| m.len()).unwrap_or(0);
    println!("scale-1g: orig built pre={orig_pre_size} post={orig_post_size} elapsed={:.1}s", t0.elapsed().as_secs_f64());

    // Build ox 1.2 GB DB
    let ox_res = catch_unwind(AssertUnwindSafe(|| -> Result<(u64, Vec<String>, Vec<String>, Vec<String>, u64), DbError> {
        let mut ox_eng = ox::OxInstance::new();
        ox_eng.open(&ox_s, false)?;
        ox_eng.exec(SCALE_1G_SCHEMA)?;
        for batch in 0..60i64 {
            let s = batch * 200 + 1;
            let e = s + 199;
            ox_eng.exec(&insert_batch_sql(s, e))?;
        }
        let pre_size = fs::metadata(&ox_db).map(|m| m.len()).unwrap_or(0);
        let pre = ox_eng.exec(SCALE_1G_SUMMARY_SQL)?;
        ox_eng.exec(&scale_1g_churn_sql())?;
        let ic = ox_eng.exec("PRAGMA integrity_check;")?;
        let post = ox_eng.exec(SCALE_1G_SUMMARY_SQL)?;
        ox_eng.close_db()?;
        let post_size = fs::metadata(&ox_db).map(|m| m.len()).unwrap_or(0);
        Ok((pre_size, pre, ic, post, post_size))
    }));

    match ox_res {
        Ok(Ok((ox_pre_size, ox_pre, ox_ic, ox_post, ox_post_size))) => {
            println!("scale-1g: ox built pre={ox_pre_size} post={ox_post_size} elapsed={:.1}s", t0.elapsed().as_secs_f64());
            let size_ok = orig_post_size > 1_100_000_000 && ox_post_size > 1_100_000_000;
            if !size_ok {
                hard_fail += 1;
                tsv.push_str(&format!("size_gt_1g\tFAIL\t{orig_post_size}\t{ox_post_size}\n"));
            } else {
                tsv.push_str(&format!("size_gt_1g\tSAME\t{orig_post_size}\t{ox_post_size}\n"));
            }
            if orig_pre == ox_pre {
                tsv.push_str("pre_churn_summary\tSAME\tmatched\tmatched\n");
            } else {
                hard_fail += 1;
                tsv.push_str("pre_churn_summary\tDIFF\tsee_log\tsee_log\n");
                save_finding(results_dir, "scale_1g_pre_churn_diff", &format!("ORIG:\n{orig_pre:#?}\nOX:\n{ox_pre:#?}\n"));
            }
            if orig_post == ox_post && orig_ic == ox_ic && ox_ic == vec!["ok".to_string()] {
                tsv.push_str("post_churn_ic_summary\tSAME\tok\tok\n");
            } else {
                hard_fail += 1;
                tsv.push_str("post_churn_ic_summary\tDIFF\tsee_log\tsee_log\n");
                save_finding(results_dir, "scale_1g_post_churn_diff", &format!("ORIG ic={orig_ic:?}\nOX ic={ox_ic:?}\nORIG:\n{orig_post:#?}\nOX:\n{ox_post:#?}\n"));
            }
            if orig_pre_size == ox_pre_size && orig_post_size == ox_post_size {
                tsv.push_str(&format!("file_size_exact\tSAME\t{orig_post_size}\t{ox_post_size}\n"));
            } else {
                hard_fail += 1;
                tsv.push_str(&format!("file_size_exact\tDIFF\t{orig_post_size}\t{ox_post_size}\n"));
                save_finding(results_dir, "scale_1g_size_diff", &format!("pre: orig={orig_pre_size} ox={ox_pre_size}\npost: orig={orig_post_size} ox={ox_post_size}\n"));
            }

            // Bidirectional cross-check
            let o_reads_x = orig::OrigEngine::open(&ox_s, true).and_then(|mut e| {
                let ic = e.exec("PRAGMA integrity_check;")?;
                let sum = e.exec(SCALE_1G_SUMMARY_SQL)?;
                let _ = e.close();
                Ok((ic, sum))
            });
            match o_reads_x {
                Ok((ic, sum)) if ic == vec!["ok".to_string()] && sum == orig_post => {
                    tsv.push_str("cross_orig_reads_ox\tSAME\tok\tok\n");
                }
                other => {
                    hard_fail += 1;
                    tsv.push_str("cross_orig_reads_ox\tXDIFF\tsee_log\tsee_log\n");
                    save_finding(results_dir, "scale_1g_orig_reads_ox", &format!("{other:#?}\nEXPECTED:\n{orig_post:#?}\n"));
                }
            }

            let x_reads_o = catch_unwind(AssertUnwindSafe(|| -> Result<(Vec<String>, Vec<String>), DbError> {
                let mut e = ox::OxInstance::new();
                e.open(&orig_s, true)?;
                let ic = e.exec("PRAGMA integrity_check;")?;
                let sum = e.exec(SCALE_1G_SUMMARY_SQL)?;
                let _ = e.close_db();
                Ok((ic, sum))
            }));
            match x_reads_o {
                Ok(Ok((ic, sum))) if ic == vec!["ok".to_string()] && sum == orig_post => {
                    tsv.push_str("cross_ox_reads_orig\tSAME\tok\tok\n");
                }
                other => {
                    hard_fail += 1;
                    tsv.push_str("cross_ox_reads_orig\tXDIFF\tsee_log\tsee_log\n");
                    let detail = match other {
                        Ok(r) => format!("{r:#?}"),
                        Err(p) => format!("PANIC({})", fmt_panic(p)),
                    };
                    save_finding(results_dir, "scale_1g_ox_reads_orig", &format!("{detail}\nEXPECTED:\n{orig_post:#?}\n"));
                }
            }
        }
        Ok(Err(e)) => {
            hard_fail += 1;
            tsv.push_str(&format!("ox_build\tERR\tok\t{}:{}\n", e.ext_code, e.message));
            save_finding(results_dir, "scale_1g_ox_err", &format!("{e:#?}\n"));
        }
        Err(p) => {
            hard_fail += 1;
            let msg = fmt_panic(p);
            tsv.push_str(&format!("ox_build\tPANIC\tok\t{msg}\n"));
            save_finding(results_dir, "scale_1g_ox_panic", &msg);
        }
    }

    remove_db_files(&orig_db);
    remove_db_files(&ox_db);
    let _ = fs::write(results_dir.join("scale_1g.tsv"), &tsv);
    println!("scale-1g: done hard_fail={hard_fail} elapsed={:.1}s\n{tsv}", t0.elapsed().as_secs_f64());
}

fn mode_scale_2g(work_dir: &Path, results_dir: &Path) {
    let t0 = Instant::now();
    let ox_db = work_dir.join("ox_2g.db");
    remove_db_files(&ox_db);
    let ox_s = ox_db.to_string_lossy().into_owned();
    let mut tsv = String::from("stage\tverdict\torig_info\tox_info\n");
    let mut hard_fail = 0usize;

    let update_sql = "UPDATE big SET tag = tag || '_2g' WHERE id IN (1, 10485, 11180, 20970, 22360, 23000);\n";

    let ox_res = catch_unwind(AssertUnwindSafe(|| -> Result<(u64, Vec<String>), DbError> {
        let mut ox_eng = ox::OxInstance::new();
        ox_eng.open(&ox_s, false)?;
        ox_eng.exec(SCALE_1G_SCHEMA)?;
        for batch in 0..115i64 {
            let s = batch * 200 + 1;
            let e = s + 199;
            ox_eng.exec(&insert_batch_sql(s, e))?;
        }
        ox_eng.exec(update_sql)?;
        let sum = ox_eng.exec(SCALE_2G_SUMMARY_SQL)?;
        ox_eng.close_db()?;
        let sz = fs::metadata(&ox_db).map(|m| m.len()).unwrap_or(0);
        Ok((sz, sum))
    }));

    match ox_res {
        Ok(Ok((sz, ox_sum))) => {
            println!("scale-2g: ox built size={sz} elapsed={:.1}s", t0.elapsed().as_secs_f64());
            if sz > 2_160_000_000 {
                tsv.push_str(&format!("size_gt_2g\tSAME\t-\t{sz}\n"));
            } else {
                hard_fail += 1;
                tsv.push_str(&format!("size_gt_2g\tFAIL\t-\t{sz}\n"));
            }

            let o_reads_x = orig::OrigEngine::open(&ox_s, true).and_then(|mut e| {
                let ic = e.exec("PRAGMA integrity_check;")?;
                let sum = e.exec(SCALE_2G_SUMMARY_SQL)?;
                let _ = e.close();
                Ok((ic, sum))
            });
            match o_reads_x {
                Ok((ic, o_sum)) if ic == vec!["ok".to_string()] && o_sum == ox_sum => {
                    tsv.push_str("orig_reads_ox_2g\tSAME\tok\tok\n");
                }
                other => {
                    hard_fail += 1;
                    tsv.push_str("orig_reads_ox_2g\tXDIFF\tsee_log\tsee_log\n");
                    save_finding(results_dir, "scale_2g_orig_reads_ox", &format!("{other:#?}\nOX:\n{ox_sum:#?}\n"));
                }
            }

            let x_reopen = catch_unwind(AssertUnwindSafe(|| -> Result<Vec<String>, DbError> {
                let mut e = ox::OxInstance::new();
                e.open(&ox_s, true)?;
                let sum = e.exec(SCALE_2G_SUMMARY_SQL)?;
                let _ = e.close_db();
                Ok(sum)
            }));
            match x_reopen {
                Ok(Ok(sum)) if sum == ox_sum => {
                    tsv.push_str("ox_reopen_2g\tSAME\t-\tok\n");
                }
                other => {
                    hard_fail += 1;
                    tsv.push_str("ox_reopen_2g\tDIFF\t-\tsee_log\n");
                    let detail = match other {
                        Ok(r) => format!("{r:#?}"),
                        Err(p) => format!("PANIC({})", fmt_panic(p)),
                    };
                    save_finding(results_dir, "scale_2g_ox_reopen", &format!("{detail}\nORIG:\n{ox_sum:#?}\n"));
                }
            }
        }
        Ok(Err(e)) => {
            hard_fail += 1;
            tsv.push_str(&format!("ox_build_2g\tERR\t-\t{}:{}\n", e.ext_code, e.message));
            save_finding(results_dir, "scale_2g_ox_err", &format!("{e:#?}\n"));
        }
        Err(p) => {
            hard_fail += 1;
            let msg = fmt_panic(p);
            tsv.push_str(&format!("ox_build_2g\tPANIC\t-\t{msg}\n"));
            save_finding(results_dir, "scale_2g_ox_panic", &msg);
        }
    }

    remove_db_files(&ox_db);
    let _ = fs::write(results_dir.join("scale_2g.tsv"), &tsv);
    println!("scale-2g: done hard_fail={hard_fail} elapsed={:.1}s\n{tsv}", t0.elapsed().as_secs_f64());
}

fn mode_scale_4g(work_dir: &Path, results_dir: &Path) {
    let t0 = Instant::now();
    let ox_db = work_dir.join("ox_4g.db");
    remove_db_files(&ox_db);
    let ox_s = ox_db.to_string_lossy().into_owned();
    let mut tsv = String::from("stage\tverdict\torig_info\tox_info\n");
    let mut hard_fail = 0usize;

    let update_sql = "UPDATE big SET tag = tag || '_4g' WHERE id IN (1, 10485, 22360, 42000, 44600);\n";

    let ox_res = catch_unwind(AssertUnwindSafe(|| -> Result<(u64, Vec<String>), DbError> {
        let mut ox_eng = ox::OxInstance::new();
        ox_eng.open(&ox_s, false)?;
        ox_eng.exec(SCALE_1G_SCHEMA)?;
        for batch in 0..223i64 {
            let s = batch * 200 + 1;
            let e = s + 199;
            ox_eng.exec(&insert_batch_sql(s, e))?;
        }
        ox_eng.exec(update_sql)?;
        let sum = ox_eng.exec(SCALE_4G_SUMMARY_SQL)?;
        ox_eng.close_db()?;
        let sz = fs::metadata(&ox_db).map(|m| m.len()).unwrap_or(0);
        Ok((sz, sum))
    }));

    match ox_res {
        Ok(Ok((sz, ox_sum))) => {
            println!("scale-4g: ox built size={sz} elapsed={:.1}s", t0.elapsed().as_secs_f64());
            if sz > 4_300_000_000 {
                tsv.push_str(&format!("size_gt_4g\tSAME\t-\t{sz}\n"));
            } else {
                hard_fail += 1;
                tsv.push_str(&format!("size_gt_4g\tFAIL\t-\t{sz}\n"));
            }

            let o_reads_x = orig::OrigEngine::open(&ox_s, true).and_then(|mut e| {
                let ic = e.exec("PRAGMA integrity_check;")?;
                let sum = e.exec(SCALE_4G_SUMMARY_SQL)?;
                let _ = e.close();
                Ok((ic, sum))
            });
            match o_reads_x {
                Ok((ic, o_sum)) if ic == vec!["ok".to_string()] && o_sum == ox_sum => {
                    tsv.push_str("orig_reads_ox_4g\tSAME\tok\tok\n");
                }
                other => {
                    hard_fail += 1;
                    tsv.push_str("orig_reads_ox_4g\tXDIFF\tsee_log\tsee_log\n");
                    save_finding(results_dir, "scale_4g_orig_reads_ox", &format!("{other:#?}\nOX:\n{ox_sum:#?}\n"));
                }
            }

            let x_reopen = catch_unwind(AssertUnwindSafe(|| -> Result<Vec<String>, DbError> {
                let mut e = ox::OxInstance::new();
                e.open(&ox_s, true)?;
                let sum = e.exec(SCALE_4G_SUMMARY_SQL)?;
                let _ = e.close_db();
                Ok(sum)
            }));
            match x_reopen {
                Ok(Ok(sum)) if sum == ox_sum => {
                    tsv.push_str("ox_reopen_4g\tSAME\t-\tok\n");
                }
                other => {
                    hard_fail += 1;
                    tsv.push_str("ox_reopen_4g\tDIFF\t-\tsee_log\n");
                    let detail = match other {
                        Ok(r) => format!("{r:#?}"),
                        Err(p) => format!("PANIC({})", fmt_panic(p)),
                    };
                    save_finding(results_dir, "scale_4g_ox_reopen", &format!("{detail}\nORIG:\n{ox_sum:#?}\n"));
                }
            }
        }
        Ok(Err(e)) => {
            hard_fail += 1;
            tsv.push_str(&format!("ox_build_4g\tERR\t-\t{}:{}\n", e.ext_code, e.message));
            save_finding(results_dir, "scale_4g_ox_err", &format!("{e:#?}\n"));
        }
        Err(p) => {
            hard_fail += 1;
            let msg = fmt_panic(p);
            tsv.push_str(&format!("ox_build_4g\tPANIC\t-\t{msg}\n"));
            save_finding(results_dir, "scale_4g_ox_panic", &msg);
        }
    }

    remove_db_files(&ox_db);
    let _ = fs::write(results_dir.join("scale_4g.tsv"), &tsv);
    println!("scale-4g: done hard_fail={hard_fail} elapsed={:.1}s\n{tsv}", t0.elapsed().as_secs_f64());
}

fn oom_workloads() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            "ddl_idx",
            "CREATE TABLE t0(id INT PRIMARY KEY, k TEXT, v INT);",
            "BEGIN;\n\
             CREATE TABLE t1(a INT, b TEXT, c BLOB);\n\
             CREATE INDEX idx_t1 ON t1(a, b);\n\
             WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 400)\n\
             INSERT INTO t1 SELECT n, printf('k%04d', n), zeroblob(128) FROM c;\n\
             ANALYZE;\n\
             COMMIT;\n",
        ),
        (
            "sort_group",
            "CREATE TABLE s(id INT PRIMARY KEY, k TEXT, v TEXT);\n\
             WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 500)\n\
             INSERT INTO s SELECT n, printf('g%02d', n % 37), printf('val_%040d', n) FROM c;",
            "SELECT k, count(*), group_concat(v) FROM s GROUP BY k ORDER BY count(*) DESC, k;",
        ),
        (
            "join_cte_win",
            "CREATE TABLE s(id INT PRIMARY KEY, k INT, v TEXT);\n\
             WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 250)\n\
             INSERT INTO s SELECT n, n % 25, printf('w_%020d', n) FROM c;",
            "WITH RECURSIVE r(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM r WHERE x < 120)\n\
             SELECT s1.k, count(*), row_number() OVER (PARTITION BY s1.k ORDER BY s1.id)\n\
             FROM s s1 JOIN r ON s1.id = r.x JOIN s s2 ON s1.k = s2.k\n\
             GROUP BY s1.id, s1.k ORDER BY 2 DESC, 1 LIMIT 50;",
        ),
        (
            "fts5_match",
            "CREATE VIRTUAL TABLE f USING fts5(body);",
            "BEGIN;\n\
             WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 200)\n\
             INSERT INTO f SELECT printf('doc %d alpha beta gamma delta epsilon %d', n, n%13) FROM c;\n\
             SELECT count(*) FROM f WHERE f MATCH 'alpha OR beta';\n\
             INSERT INTO f(f) VALUES('optimize');\n\
             COMMIT;\n",
        ),
        (
            "json_agg",
            "CREATE TABLE s(id INT PRIMARY KEY, k TEXT, v TEXT);\n\
             WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 300)\n\
             INSERT INTO s SELECT n, printf('key_%04d', n), printf('%050d', n) FROM c;",
            "SELECT length(json_group_object(k, json_object('v', v, 'i', id))) FROM s;",
        ),
        (
            "wal_ckpt",
            "PRAGMA page_size=4096;\n\
             PRAGMA journal_mode=WAL;\n\
             PRAGMA wal_autocheckpoint=0;\n\
             CREATE TABLE w(id INT PRIMARY KEY, b BLOB);",
            "BEGIN;\n\
             WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 200)\n\
             INSERT INTO w SELECT n, zeroblob(1200) FROM c;\n\
             UPDATE w SET b = zeroblob(1400) WHERE id % 2 = 0;\n\
             COMMIT;\n\
             PRAGMA wal_checkpoint(TRUNCATE);\n",
        ),
    ]
}

fn classify_res(r: &Result<Vec<String>, DbError>) -> &'static str {
    match r {
        Ok(_) => "OK",
        Err(e) if is_nomem(e) => "NOMEM",
        Err(_) => "OTHER_ERR",
    }
}

fn mode_oom_sweep(work_dir: &Path, results_dir: &Path) {
    let t0 = Instant::now();
    let limits: [i64; 12] = [
        16384, 32768, 65536, 98304, 131072, 196608, 262144, 393216, 524288, 786432, 1048576,
        2097152,
    ];
    let mut tsv = String::from(
        "workload\tlimit\torig_status\torig_ext\tox_status\tox_ext\torig_ic\tox_ic\tox_mem_before\tox_mem_after\tverdict\n",
    );
    let mut hard_findings = 0usize;
    let mut saved = 0usize;

    for (wname, setup_sql, work_sql) in oom_workloads() {
        for limit in limits {
            let orig_db = work_dir.join(format!("oom_orig_{wname}_{limit}.db"));
            let ox_db = work_dir.join(format!("oom_ox_{wname}_{limit}.db"));
            remove_db_files(&orig_db);
            remove_db_files(&ox_db);
            let orig_s = orig_db.to_string_lossy().into_owned();
            let ox_s = ox_db.to_string_lossy().into_owned();

            // Original SQLite
            orig::set_hard_heap_limit(0);
            let (orig_status, orig_ext, orig_ic_s) = {
                let mut eng = orig::OrigEngine::open(&orig_s, false).expect("oom orig open");
                let _ = eng.exec(setup_sql);
                orig::set_hard_heap_limit(limit);
                let res = eng.exec(work_sql);
                orig::set_hard_heap_limit(0);
                let _ = eng.close();
                let (st, ext) = match &res {
                    Ok(_) => ("OK", 0),
                    Err(e) => (classify_res(&res), e.ext_code),
                };
                let ic = orig::OrigEngine::open(&orig_s, true)
                    .and_then(|mut e| {
                        let r = e.exec("PRAGMA integrity_check;");
                        let _ = e.close();
                        r
                    })
                    .map(|v| v.join(","))
                    .unwrap_or_else(|e| format!("ERR:{}", e.ext_code));
                (st, ext, ic)
            };

            // ox-sqlite
            let ox_out = catch_unwind(AssertUnwindSafe(|| {
                let mut inst = ox::OxInstance::new();
                inst.set_hard_heap_limit(0);
                let mem_before = inst.memory_used();
                inst.open(&ox_s, false).expect("oom ox open");
                let _ = inst.exec(setup_sql);
                inst.set_hard_heap_limit(limit);
                let res = inst.exec(work_sql);
                inst.set_hard_heap_limit(0);
                let _ = inst.close_db();
                let mem_after = inst.memory_used();
                (res, mem_before, mem_after)
            }));

            let (ox_status, ox_ext, ox_ic_s, mem_before, mem_after, ox_err_msg) = match ox_out {
                Ok((res, mb, ma)) => {
                    let (st, ext, msg) = match &res {
                        Ok(_) => ("OK", 0, String::new()),
                        Err(e) => (classify_res(&res), e.ext_code, e.message.clone()),
                    };
                    let ic = orig::OrigEngine::open(&ox_s, true)
                        .and_then(|mut e| {
                            let r = e.exec("PRAGMA integrity_check;");
                            let _ = e.close();
                            r
                        })
                        .map(|v| v.join(","))
                        .unwrap_or_else(|e| format!("ERR:{}", e.ext_code));
                    (st, ext, ic, mb, ma, msg)
                }
                Err(p) => ("PANIC", -1, "SKIP".to_string(), 0, 0, fmt_panic(p)),
            };

            let verdict = if ox_status == "PANIC" {
                "PANIC"
            } else if ox_ic_s != "ok" && orig_ic_s == "ok" {
                "CORRUPT_AFTER_OOM"
            } else if ox_status == "OTHER_ERR" && orig_status != "OTHER_ERR" {
                "UNEXPECTED_NON_NOMEM_ERR"
            } else if mem_after > mem_before + LEAK_TOLERANCE_BYTES {
                "LEAK"
            } else if orig_status != ox_status {
                "BUDGET_DIFF"
            } else {
                "SAME"
            };

            if matches!(
                verdict,
                "PANIC" | "CORRUPT_AFTER_OOM" | "UNEXPECTED_NON_NOMEM_ERR" | "LEAK"
            ) {
                hard_findings += 1;
                if saved < 20 {
                    saved += 1;
                    save_finding(
                        results_dir,
                        &format!("oom_{saved:02}_{verdict}_{wname}_{limit}"),
                        &format!(
                            "workload={wname} limit={limit} verdict={verdict}\n\
                             orig={orig_status}({orig_ext}) ic={orig_ic_s}\n\
                             ox={ox_status}({ox_ext}) ic={ox_ic_s} mem_before={mem_before} mem_after={mem_after}\n\
                             ox_msg={ox_err_msg}\n\
                             SETUP:\n{setup_sql}\nWORKLOAD:\n{work_sql}\n"
                        ),
                    );
                }
            }

            tsv.push_str(&format!(
                "{wname}\t{limit}\t{orig_status}\t{orig_ext}\t{ox_status}\t{ox_ext}\t{orig_ic_s}\t{ox_ic_s}\t{mem_before}\t{mem_after}\t{verdict}\n"
            ));
            remove_db_files(&orig_db);
            remove_db_files(&ox_db);
        }
    }

    let _ = fs::write(results_dir.join("oom_sweep.tsv"), &tsv);
    println!(
        "oom-sweep: done cases={} hard_findings={hard_findings} elapsed={:.1}s",
        oom_workloads().len() * limits.len(),
        t0.elapsed().as_secs_f64()
    );
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut mode: Option<String> = None;
    let mut work_dir: Option<PathBuf> = None;
    let mut results_dir: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--mode" => {
                i += 1;
                mode = args.get(i).cloned();
            }
            "--work-dir" => {
                i += 1;
                work_dir = args.get(i).map(PathBuf::from);
            }
            "--results-dir" => {
                i += 1;
                results_dir = args.get(i).map(PathBuf::from);
            }
            other => {
                eprintln!("unknown arg: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    let mode = mode.expect("--mode required");
    let work_dir = work_dir.expect("--work-dir required");
    let results_dir = results_dir.expect("--results-dir required");
    fs::create_dir_all(&work_dir).expect("mkdir work_dir");
    fs::create_dir_all(&results_dir).expect("mkdir results_dir");

    let run = move || match mode.as_str() {
        "scale-1g" => mode_scale_1g(&work_dir, &results_dir),
        "scale-2g" => mode_scale_2g(&work_dir, &results_dir),
        "scale-4g" => mode_scale_4g(&work_dir, &results_dir),
        "oom-sweep" => mode_oom_sweep(&work_dir, &results_dir),
        other => {
            eprintln!("unknown mode: {other}");
            std::process::exit(2);
        }
    };
    let handle = thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(run)
        .expect("spawn probe thread");
    handle.join().expect("probe thread panicked");
}
