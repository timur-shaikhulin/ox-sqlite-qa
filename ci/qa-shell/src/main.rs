use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::process;

#[cfg(all(feature = "orig", feature = "ox"))]
compile_error!("enable exactly one of features `orig` or `ox`");
#[cfg(not(any(feature = "orig", feature = "ox")))]
compile_error!("enable exactly one of features `orig` or `ox`");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColType {
    Integer,
    Float,
    Text,
    Blob,
    Null,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepResult {
    Row,
    Done,
}

#[derive(Debug)]
struct DbError {
    ext_code: i32,
    message: String,
}

#[cfg(feature = "orig")]
mod backend {
    use super::{ColType, DbError, StepResult};
    use std::ffi::{CStr, CString};
    use std::os::raw::{c_char, c_int, c_void};
    use std::ptr;
    use std::slice;

    #[repr(C)]
    struct Sqlite3 {
        _private: [u8; 0],
    }

    #[repr(C)]
    struct Sqlite3Stmt {
        _private: [u8; 0],
    }

    const SQLITE_OK: c_int = 0;
    const SQLITE_ROW: c_int = 100;
    const SQLITE_DONE: c_int = 101;
    const SQLITE_INTEGER: c_int = 1;
    const SQLITE_FLOAT: c_int = 2;
    const SQLITE_TEXT: c_int = 3;
    const SQLITE_BLOB: c_int = 4;
    const SQLITE_NULL: c_int = 5;
    const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;
    const SQLITE_OPEN_READWRITE: c_int = 0x0000_0002;
    const SQLITE_OPEN_CREATE: c_int = 0x0000_0004;

    extern "C" {
        fn sqlite3_open_v2(
            filename: *const c_char,
            pp_db: *mut *mut Sqlite3,
            flags: c_int,
            z_vfs: *const c_char,
        ) -> c_int;
        fn sqlite3_close_v2(db: *mut Sqlite3) -> c_int;
        fn sqlite3_complete(sql: *const c_char) -> c_int;
        fn sqlite3_prepare_v2(
            db: *mut Sqlite3,
            z_sql: *const c_char,
            n_byte: c_int,
            pp_stmt: *mut *mut Sqlite3Stmt,
            pz_tail: *mut *const c_char,
        ) -> c_int;
        fn sqlite3_step(stmt: *mut Sqlite3Stmt) -> c_int;
        fn sqlite3_finalize(stmt: *mut Sqlite3Stmt) -> c_int;
        fn sqlite3_column_count(stmt: *mut Sqlite3Stmt) -> c_int;
        fn sqlite3_column_name(stmt: *mut Sqlite3Stmt, n: c_int) -> *const c_char;
        fn sqlite3_column_type(stmt: *mut Sqlite3Stmt, i_col: c_int) -> c_int;
        fn sqlite3_column_text(stmt: *mut Sqlite3Stmt, i_col: c_int) -> *const u8;
        fn sqlite3_column_blob(stmt: *mut Sqlite3Stmt, i_col: c_int) -> *const c_void;
        fn sqlite3_column_bytes(stmt: *mut Sqlite3Stmt, i_col: c_int) -> c_int;
        fn sqlite3_errmsg(db: *mut Sqlite3) -> *const c_char;
        fn sqlite3_extended_errcode(db: *mut Sqlite3) -> c_int;
        fn sqlite3_errstr(rc: c_int) -> *const c_char;
    }

    pub struct Stmt {
        ptr: *mut Sqlite3Stmt,
    }

    pub struct Engine {
        db: *mut Sqlite3,
    }

    unsafe fn c_str_to_string(p: *const c_char) -> Option<String> {
        if p.is_null() {
            None
        } else {
            Some(CStr::from_ptr(p).to_string_lossy().into_owned())
        }
    }

    unsafe fn error_from_db(db: *mut Sqlite3, fallback_rc: c_int) -> DbError {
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
        DbError { ext_code, message }
    }

    impl Engine {
        pub fn open(path: &str, readonly: bool) -> Result<Self, DbError> {
            let cpath = CString::new(path).map_err(|_| DbError {
                ext_code: 1,
                message: "invalid NUL byte in database path".to_string(),
            })?;
            let flags = if readonly {
                SQLITE_OPEN_READONLY
            } else {
                SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE
            };
            let mut db: *mut Sqlite3 = ptr::null_mut();
            let rc = unsafe { sqlite3_open_v2(cpath.as_ptr(), &mut db, flags, ptr::null()) };
            if rc != SQLITE_OK {
                let err = unsafe { error_from_db(db, rc) };
                if !db.is_null() {
                    unsafe {
                        sqlite3_close_v2(db);
                    }
                }
                return Err(err);
            }
            Ok(Self { db })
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
                    ext_code: rc,
                    message: unsafe {
                        c_str_to_string(sqlite3_errstr(rc))
                            .unwrap_or_else(|| format!("error {rc}"))
                    },
                });
            }
            Ok(())
        }

        pub fn complete(&mut self, sql: &str) -> bool {
            let prefix = sql.split('\0').next().unwrap_or("");
            let Ok(csql) = CString::new(prefix) else {
                return false;
            };
            unsafe { sqlite3_complete(csql.as_ptr()) != 0 }
        }

        pub fn prepare<'s>(&mut self, sql: &'s [u8]) -> Result<(Option<Stmt>, &'s [u8]), DbError> {
            if sql.is_empty() {
                return Ok((None, &[]));
            }
            let n_byte = c_int::try_from(sql.len()).map_err(|_| DbError {
                ext_code: 18,
                message: "SQL statement too large".to_string(),
            })?;
            let mut stmt: *mut Sqlite3Stmt = ptr::null_mut();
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
                let err = unsafe { error_from_db(self.db, rc) };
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
                Ok((Some(Stmt { ptr: stmt }), rest))
            }
        }

        pub fn step(&mut self, stmt: &Stmt) -> Result<StepResult, DbError> {
            let rc = unsafe { sqlite3_step(stmt.ptr) };
            match rc {
                SQLITE_ROW => Ok(StepResult::Row),
                SQLITE_DONE => Ok(StepResult::Done),
                _ => Err(unsafe { error_from_db(self.db, rc) }),
            }
        }

        pub fn finalize(&mut self, stmt: Stmt) -> Result<(), DbError> {
            let rc = unsafe { sqlite3_finalize(stmt.ptr) };
            if rc != SQLITE_OK {
                return Err(unsafe { error_from_db(self.db, rc) });
            }
            Ok(())
        }

        pub fn column_count(&mut self, stmt: &Stmt) -> i32 {
            unsafe { sqlite3_column_count(stmt.ptr) }
        }

        pub fn column_name(&mut self, stmt: &Stmt, col: i32) -> String {
            unsafe { c_str_to_string(sqlite3_column_name(stmt.ptr, col)).unwrap_or_default() }
        }

        pub fn column_value_bytes(&mut self, stmt: &Stmt, col: i32) -> (ColType, Option<Vec<u8>>) {
            let ty = match unsafe { sqlite3_column_type(stmt.ptr, col) } {
                SQLITE_INTEGER => ColType::Integer,
                SQLITE_FLOAT => ColType::Float,
                SQLITE_TEXT => ColType::Text,
                SQLITE_BLOB => ColType::Blob,
                SQLITE_NULL => ColType::Null,
                _ => ColType::Null,
            };
            match ty {
                ColType::Null => (ty, None),
                ColType::Text | ColType::Blob => unsafe {
                    let p = sqlite3_column_blob(stmt.ptr, col) as *const u8;
                    let n = sqlite3_column_bytes(stmt.ptr, col);
                    let bytes = if p.is_null() || n <= 0 {
                        Vec::new()
                    } else {
                        slice::from_raw_parts(p, n as usize).to_vec()
                    };
                    (ty, Some(bytes))
                },
                ColType::Integer | ColType::Float => unsafe {
                    let p = sqlite3_column_text(stmt.ptr, col);
                    let n = sqlite3_column_bytes(stmt.ptr, col);
                    let bytes = if p.is_null() || n <= 0 {
                        Vec::new()
                    } else {
                        slice::from_raw_parts(p, n as usize).to_vec()
                    };
                    (ty, Some(bytes))
                },
            }
        }
    }

    impl Drop for Engine {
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

#[cfg(feature = "ox")]
mod backend {
    use super::{ColType, DbError, StepResult};
    use ox_sqlite::{
        sqlite3, sqlite3_stmt, Datatype, Error as OxError, Handle, Library, OpenFlags, ResultCode,
        Step,
    };

    pub struct Stmt {
        handle: Handle<sqlite3_stmt>,
    }

    pub struct Engine {
        lib: Library<'static>,
        db: Option<Handle<sqlite3>>,
    }

    fn map_error(lib: &mut Library<'static>, err: OxError) -> DbError {
        let message = err.message.unwrap_or_else(|| {
            lib.sqlite3_errstr(ResultCode(err.code))
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("error {}", err.code))
        });
        DbError {
            ext_code: err.extended_code,
            message,
        }
    }

    impl Engine {
        pub fn open(path: &str, readonly: bool) -> Result<Self, DbError> {
            let mut lib = Library::new();
            let flags = if readonly {
                OpenFlags::SQLITE_OPEN_READONLY
            } else {
                OpenFlags(OpenFlags::SQLITE_OPEN_READWRITE.0 | OpenFlags::SQLITE_OPEN_CREATE.0)
            };
            match lib.sqlite3_open_v2(path, flags, None) {
                Ok(db) => Ok(Self { lib, db: Some(db) }),
                Err(e) => Err(map_error(&mut lib, e)),
            }
        }

        pub fn close(mut self) -> Result<(), DbError> {
            if let Some(db) = self.db.take() {
                self.lib
                    .sqlite3_close_v2(db)
                    .map_err(|e| map_error(&mut self.lib, e))?;
            }
            Ok(())
        }

        pub fn complete(&mut self, sql: &str) -> bool {
            let prefix = sql.split('\0').next().unwrap_or("");
            self.lib.sqlite3_complete(prefix) != 0
        }

        pub fn prepare<'s>(&mut self, sql: &'s [u8]) -> Result<(Option<Stmt>, &'s [u8]), DbError> {
            if sql.is_empty() {
                return Ok((None, &[]));
            }
            let db = self.db.expect("database is open");
            let (stmt, tail) = self
                .lib
                .sqlite3_prepare_v2(db, Some(sql))
                .map_err(|e| map_error(&mut self.lib, e))?;
            Ok((stmt.map(|handle| Stmt { handle }), tail))
        }

        pub fn step(&mut self, stmt: &Stmt) -> Result<StepResult, DbError> {
            match self.lib.sqlite3_step(stmt.handle) {
                Ok(Step::Row) => Ok(StepResult::Row),
                Ok(Step::Done) => Ok(StepResult::Done),
                Err(e) => Err(map_error(&mut self.lib, e)),
            }
        }

        pub fn finalize(&mut self, stmt: Stmt) -> Result<(), DbError> {
            self.lib
                .sqlite3_finalize(stmt.handle)
                .map_err(|e| map_error(&mut self.lib, e))
        }

        pub fn column_count(&mut self, stmt: &Stmt) -> i32 {
            self.lib.sqlite3_column_count(stmt.handle)
        }

        pub fn column_name(&mut self, stmt: &Stmt, col: i32) -> String {
            self.lib
                .sqlite3_column_name(stmt.handle, col)
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        }

        pub fn column_value_bytes(&mut self, stmt: &Stmt, col: i32) -> (ColType, Option<Vec<u8>>) {
            let dt = self.lib.sqlite3_column_type(stmt.handle, col);
            let ty = if dt == Datatype::SQLITE_INTEGER {
                ColType::Integer
            } else if dt == Datatype::SQLITE_FLOAT {
                ColType::Float
            } else if dt == Datatype::SQLITE_TEXT {
                ColType::Text
            } else if dt == Datatype::SQLITE_BLOB {
                ColType::Blob
            } else {
                ColType::Null
            };
            match ty {
                ColType::Null => (ty, None),
                ColType::Text | ColType::Blob => {
                    let bytes = self
                        .lib
                        .sqlite3_column_blob(stmt.handle, col)
                        .map(|b| b.to_vec())
                        .unwrap_or_default();
                    (ty, Some(bytes))
                }
                ColType::Integer | ColType::Float => {
                    let bytes = self
                        .lib
                        .sqlite3_column_text(stmt.handle, col)
                        .map(|s| s.to_bytes().to_vec())
                        .unwrap_or_default();
                    (ty, Some(bytes))
                }
            }
        }
    }

    impl Drop for Engine {
        fn drop(&mut self) {
            if let Some(db) = self.db.take() {
                let _ = self.lib.sqlite3_close_v2(db);
            }
        }
    }
}

use backend::Engine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutputMode {
    List,
    Csv,
    Quote,
    Line,
}

struct State {
    engine: Engine,
    mode: OutputMode,
    headers: bool,
    separator: Vec<u8>,
    row_separator: Vec<u8>,
    nullvalue: Vec<u8>,
    bail: bool,
    echo: bool,
    had_error: bool,
    exit_requested: Option<i32>,
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn unescape_sep(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b't' => {
                    out.push(b'\t');
                    i += 2;
                    continue;
                }
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                    continue;
                }
                b'r' => {
                    out.push(b'\r');
                    i += 2;
                    continue;
                }
                b'\\' => {
                    out.push(b'\\');
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn parse_dot_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '"' || ch == '\'' {
            let quote = ch;
            chars.next();
            let mut arg = String::new();
            while let Some(c) = chars.next() {
                if c == '\\' && quote == '"' {
                    if let Some(esc) = chars.next() {
                        match esc {
                            'n' => arg.push('\n'),
                            'r' => arg.push('\r'),
                            't' => arg.push('\t'),
                            other => arg.push(other),
                        }
                    }
                } else if c == quote {
                    break;
                } else {
                    arg.push(c);
                }
            }
            args.push(arg);
        } else {
            let mut arg = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                arg.push(c);
                chars.next();
            }
            args.push(arg);
        }
    }
    args
}

fn write_csv_field(out: &mut impl Write, val: &[u8]) -> io::Result<()> {
    let needs_quote = val.iter().any(|&b| matches!(b, b',' | b'"' | b'\r' | b'\n'));
    if !needs_quote {
        return out.write_all(val);
    }
    out.write_all(b"\"")?;
    for &b in val {
        if b == b'"' {
            out.write_all(b"\"\"")?;
        } else {
            out.write_all(&[b])?;
        }
    }
    out.write_all(b"\"")
}

fn write_sql_quote_field(out: &mut impl Write, ty: ColType, val: Option<&[u8]>) -> io::Result<()> {
    match (ty, val) {
        (ColType::Null, _) | (_, None) => out.write_all(b"NULL"),
        (ColType::Integer | ColType::Float, Some(b)) => out.write_all(b),
        (ColType::Text, Some(b)) => {
            out.write_all(b"'")?;
            for &ch in b {
                if ch == b'\'' {
                    out.write_all(b"''")?;
                } else {
                    out.write_all(&[ch])?;
                }
            }
            out.write_all(b"'")
        }
        (ColType::Blob, Some(b)) => {
            out.write_all(b"X'")?;
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            for &byte in b {
                out.write_all(&[HEX[(byte >> 4) as usize], HEX[(byte & 0x0f) as usize]])?;
            }
            out.write_all(b"'")
        }
    }
}

fn write_row(
    state: &State,
    out: &mut impl Write,
    names: &[String],
    values: &[(ColType, Option<Vec<u8>>)],
    first_row: bool,
) -> io::Result<()> {
    match state.mode {
        OutputMode::List => {
            if state.headers && first_row {
                for (i, name) in names.iter().enumerate() {
                    if i > 0 {
                        out.write_all(&state.separator)?;
                    }
                    out.write_all(name.as_bytes())?;
                }
                out.write_all(&state.row_separator)?;
            }
            for (i, (_, v)) in values.iter().enumerate() {
                if i > 0 {
                    out.write_all(&state.separator)?;
                }
                match v {
                    None => out.write_all(&state.nullvalue)?,
                    Some(b) => out.write_all(b)?,
                }
            }
            out.write_all(&state.row_separator)
        }
        OutputMode::Csv => {
            if state.headers && first_row {
                for (i, name) in names.iter().enumerate() {
                    if i > 0 {
                        out.write_all(b",")?;
                    }
                    write_csv_field(out, name.as_bytes())?;
                }
                out.write_all(b"\r\n")?;
            }
            for (i, (_, v)) in values.iter().enumerate() {
                if i > 0 {
                    out.write_all(b",")?;
                }
                match v {
                    None => out.write_all(&state.nullvalue)?,
                    Some(b) => write_csv_field(out, b)?,
                }
            }
            out.write_all(b"\r\n")
        }
        OutputMode::Quote => {
            if state.headers && first_row {
                for (i, name) in names.iter().enumerate() {
                    if i > 0 {
                        out.write_all(b",")?;
                    }
                    write_sql_quote_field(out, ColType::Text, Some(name.as_bytes()))?;
                }
                out.write_all(b"\n")?;
            }
            for (i, (ty, v)) in values.iter().enumerate() {
                if i > 0 {
                    out.write_all(b",")?;
                }
                write_sql_quote_field(out, *ty, v.as_deref())?;
            }
            out.write_all(b"\n")
        }
        OutputMode::Line => {
            if !first_row {
                out.write_all(b"\n")?;
            }
            for (name, (_, v)) in names.iter().zip(values.iter()) {
                out.write_all(name.as_bytes())?;
                out.write_all(b" = ")?;
                match v {
                    None => out.write_all(&state.nullvalue)?,
                    Some(b) => out.write_all(b)?,
                }
                out.write_all(b"\n")?;
            }
            Ok(())
        }
    }
}

fn run_sql_bytes(state: &mut State, sql: &[u8], line_no: usize, out: &mut impl Write) {
    if state.echo {
        let _ = out.write_all(sql);
        if !sql.ends_with(b"\n") {
            let _ = out.write_all(b"\n");
        }
    }
    let mut rest = sql;
    while !rest.is_empty() {
        if rest.iter().all(|b| b.is_ascii_whitespace()) {
            break;
        }
        match state.engine.prepare(rest) {
            Ok((Some(stmt), tail)) => {
                let col_count = state.engine.column_count(&stmt);
                let mut names = Vec::new();
                if col_count > 0 {
                    names.reserve(col_count as usize);
                    for i in 0..col_count {
                        names.push(state.engine.column_name(&stmt, i));
                    }
                }
                let mut first_row = true;
                let mut step_err = false;
                loop {
                    match state.engine.step(&stmt) {
                        Ok(StepResult::Row) => {
                            let mut vals = Vec::with_capacity(col_count.max(0) as usize);
                            for i in 0..col_count {
                                vals.push(state.engine.column_value_bytes(&stmt, i));
                            }
                            if let Err(e) = write_row(state, out, &names, &vals, first_row) {
                                eprintln!("Error writing output: {e}");
                                state.had_error = true;
                                step_err = true;
                                break;
                            }
                            first_row = false;
                        }
                        Ok(StepResult::Done) => break,
                        Err(e) => {
                            eprintln!(
                                "Runtime error near line {line_no}: {} ({})",
                                e.message, e.ext_code
                            );
                            state.had_error = true;
                            step_err = true;
                            break;
                        }
                    }
                }
                let fin_res = state.engine.finalize(stmt);
                if !step_err {
                    if let Err(e) = fin_res {
                        eprintln!(
                            "Runtime error near line {line_no}: {} ({})",
                            e.message, e.ext_code
                        );
                        state.had_error = true;
                        if state.bail {
                            break;
                        }
                    }
                } else if state.bail {
                    break;
                }
                if tail.len() >= rest.len() {
                    break;
                }
                rest = tail;
            }
            Ok((None, tail)) => {
                if tail.len() >= rest.len() {
                    break;
                }
                rest = tail;
            }
            Err(e) => {
                eprintln!(
                    "Parse error near line {line_no}: {} ({})",
                    e.message, e.ext_code
                );
                state.had_error = true;
                break;
            }
        }
    }
}

fn query_rows(
    engine: &mut Engine,
    sql: &str,
) -> Result<Vec<Vec<(ColType, Option<Vec<u8>>)>>, DbError> {
    let mut rows = Vec::new();
    let mut rest = sql.as_bytes();
    while !rest.is_empty() && !rest.iter().all(|b| b.is_ascii_whitespace()) {
        let (stmt_opt, tail) = engine.prepare(rest)?;
        if let Some(stmt) = stmt_opt {
            let col_count = engine.column_count(&stmt);
            let mut step_err = None;
            loop {
                match engine.step(&stmt) {
                    Ok(StepResult::Row) => {
                        let mut row = Vec::with_capacity(col_count.max(0) as usize);
                        for i in 0..col_count {
                            row.push(engine.column_value_bytes(&stmt, i));
                        }
                        rows.push(row);
                    }
                    Ok(StepResult::Done) => break,
                    Err(e) => {
                        step_err = Some(e);
                        break;
                    }
                }
            }
            let fin_res = engine.finalize(stmt);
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
    Ok(rows)
}

fn bytes_to_string(v: &Option<Vec<u8>>) -> String {
    v.as_deref()
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}

fn run_dump(state: &mut State, out: &mut impl Write) {
    let res: Result<(), DbError> = (|| {
        let _ = writeln!(out, "PRAGMA foreign_keys=OFF;");
        let _ = writeln!(out, "BEGIN TRANSACTION;");
        let tables = query_rows(
            &mut state.engine,
            "SELECT name, sql FROM sqlite_schema \
             WHERE type='table' AND sql IS NOT NULL \
             ORDER BY rowid",
        )?;
        let mut has_sequence = false;
        for row in tables {
            let name = bytes_to_string(&row[0].1);
            let sql = bytes_to_string(&row[1].1);
            if name == "sqlite_sequence" {
                has_sequence = true;
                continue;
            }
            if name.starts_with("sqlite_") {
                continue;
            }
            let _ = writeln!(out, "{sql};");
            let esc = quote_ident(&name);
            let info_sql = format!("PRAGMA table_info({esc})");
            let cols: Vec<String> = query_rows(&mut state.engine, &info_sql)?
                .into_iter()
                .map(|r| bytes_to_string(&r[1].1))
                .collect();
            if cols.is_empty() {
                continue;
            }
            let quoted_cols: Vec<String> = cols
                .iter()
                .map(|c| format!("quote({})", quote_ident(c)))
                .collect();
            let sel = format!("SELECT {} FROM {esc}", quoted_cols.join(","));
            let data_rows = query_rows(&mut state.engine, &sel)?;
            for dr in data_rows {
                let _ = write!(out, "INSERT INTO {esc} VALUES(");
                for (i, (_, v)) in dr.iter().enumerate() {
                    if i > 0 {
                        let _ = write!(out, ",");
                    }
                    if let Some(b) = v {
                        let _ = out.write_all(b);
                    } else {
                        let _ = write!(out, "NULL");
                    }
                }
                let _ = writeln!(out, ");");
            }
        }
        if has_sequence {
            let _ = writeln!(out, "DELETE FROM sqlite_sequence;");
            let seq_rows = query_rows(
                &mut state.engine,
                "SELECT quote(\"name\"), quote(\"seq\") FROM \"sqlite_sequence\"",
            )?;
            for sr in seq_rows {
                let _ = write!(out, "INSERT INTO sqlite_sequence VALUES(");
                for (i, (_, v)) in sr.iter().enumerate() {
                    if i > 0 {
                        let _ = write!(out, ",");
                    }
                    if let Some(b) = v {
                        let _ = out.write_all(b);
                    } else {
                        let _ = write!(out, "NULL");
                    }
                }
                let _ = writeln!(out, ");");
            }
        }
        let others = query_rows(
            &mut state.engine,
            "SELECT sql FROM sqlite_schema \
             WHERE type IN ('index', 'trigger', 'view') AND sql IS NOT NULL \
             ORDER BY rowid",
        )?;
        for row in others {
            let sql = bytes_to_string(&row[0].1);
            let _ = writeln!(out, "{sql};");
        }
        let _ = writeln!(out, "COMMIT;");
        Ok(())
    })();
    if let Err(e) = res {
        eprintln!("Error during .dump: {} ({})", e.message, e.ext_code);
        state.had_error = true;
    }
}

fn parse_on_off(arg: Option<&str>) -> Option<bool> {
    match arg {
        Some("on") | Some("ON") | Some("1") | Some("yes") | Some("true") => Some(true),
        Some("off") | Some("OFF") | Some("0") | Some("no") | Some("false") => Some(false),
        _ => None,
    }
}

fn run_dot_command(state: &mut State, line: &str, line_no: usize, out: &mut impl Write) {
    let args = parse_dot_args(line.trim());
    if args.is_empty() {
        return;
    }
    let cmd = args[0].as_str();
    match cmd {
        ".dump" => run_dump(state, out),
        ".headers" | ".header" => {
            if let Some(b) = parse_on_off(args.get(1).map(String::as_str)) {
                state.headers = b;
            } else {
                eprintln!("Usage: .headers on|off");
                state.had_error = true;
            }
        }
        ".separator" => {
            if let Some(col) = args.get(1) {
                state.separator = unescape_sep(col);
                if let Some(row) = args.get(2) {
                    state.row_separator = unescape_sep(row);
                }
            } else {
                eprintln!("Usage: .separator COL ?ROW?");
                state.had_error = true;
            }
        }
        ".nullvalue" => {
            if let Some(val) = args.get(1) {
                state.nullvalue = val.as_bytes().to_vec();
            } else {
                state.nullvalue.clear();
            }
        }
        ".bail" => {
            if let Some(b) = parse_on_off(args.get(1).map(String::as_str)) {
                state.bail = b;
            } else {
                eprintln!("Usage: .bail on|off");
                state.had_error = true;
            }
        }
        ".echo" => {
            if let Some(b) = parse_on_off(args.get(1).map(String::as_str)) {
                state.echo = b;
            } else {
                eprintln!("Usage: .echo on|off");
                state.had_error = true;
            }
        }
        ".mode" => match args.get(1).map(String::as_str) {
            Some("list") => state.mode = OutputMode::List,
            Some("csv") => state.mode = OutputMode::Csv,
            Some("quote") => state.mode = OutputMode::Quote,
            Some("line") => state.mode = OutputMode::Line,
            _ => {
                eprintln!("Usage: .mode list|csv|quote|line");
                state.had_error = true;
            }
        },
        ".tables" => {
            match query_rows(
                &mut state.engine,
                "SELECT name FROM sqlite_schema WHERE type IN ('table','view') \
                 AND name NOT LIKE 'sqlite_%' ORDER BY name",
            ) {
                Ok(rows) => {
                    for row in rows {
                        let _ = writeln!(out, "{}", bytes_to_string(&row[0].1));
                    }
                }
                Err(e) => {
                    eprintln!("Error: {} ({})", e.message, e.ext_code);
                    state.had_error = true;
                }
            }
        }
        ".schema" => {
            let sql = if let Some(pat) = args.get(1) {
                let esc = pat.replace('\'', "''");
                format!(
                    "SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL AND name LIKE '{esc}' ORDER BY rowid"
                )
            } else {
                "SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY rowid".to_string()
            };
            match query_rows(&mut state.engine, &sql) {
                Ok(rows) => {
                    for row in rows {
                        let _ = writeln!(out, "{};", bytes_to_string(&row[0].1));
                    }
                }
                Err(e) => {
                    eprintln!("Error: {} ({})", e.message, e.ext_code);
                    state.had_error = true;
                }
            }
        }
        ".read" => {
            if let Some(path) = args.get(1) {
                match fs::File::open(path) {
                    Ok(f) => run_reader(state, BufReader::new(f), out),
                    Err(e) => {
                        eprintln!("Error: cannot open \"{path}\": {e}");
                        state.had_error = true;
                    }
                }
            } else {
                eprintln!("Usage: .read FILE");
                state.had_error = true;
            }
        }
        ".open" => {
            let mut ro = false;
            let mut path = ":memory:";
            for a in &args[1..] {
                if a == "--readonly" {
                    ro = true;
                } else {
                    path = a.as_str();
                }
            }
            match Engine::open(path, ro) {
                Ok(eng) => state.engine = eng,
                Err(e) => {
                    eprintln!("Error: unable to open database \"{path}\": {}", e.message);
                    state.had_error = true;
                }
            }
        }
        ".quit" => {
            state.exit_requested = Some(0);
        }
        ".exit" => {
            let code = args
                .get(1)
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(0);
            state.exit_requested = Some(code);
        }
        other => {
            eprintln!("Error near line {line_no}: unknown command or invalid arguments: \"{other}\"");
            state.had_error = true;
        }
    }
}

/// True if `sql` holds nothing but white space and finished comments, as in the
/// sqlite3 shell: such lines are dropped, so that a dot command may follow them.
fn only_comments(sql: &[u8]) -> bool {
    let mut i = 0;
    while i < sql.len() {
        let rest = &sql[i..];
        if rest[0].is_ascii_whitespace() {
            i += 1;
        } else if rest.starts_with(b"--") {
            i += rest.iter().position(|&b| b == b'\n').map_or(rest.len(), |n| n + 1);
        } else if rest.starts_with(b"/*") {
            match rest[2..].windows(2).position(|w| w == b"*/") {
                Some(n) => i += n + 4,
                None => return false,
            }
        } else {
            return false;
        }
    }
    true
}

fn run_reader(state: &mut State, mut reader: impl BufRead, out: &mut impl Write) {
    let mut line_buf = Vec::new();
    let mut sql_buf: Vec<u8> = Vec::new();
    let mut line_no: usize = 0;
    let mut stmt_line: usize = 1;
    loop {
        line_buf.clear();
        match reader.read_until(b'\n', &mut line_buf) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => {
                eprintln!("Error reading input: {e}");
                state.had_error = true;
                break;
            }
        }
        line_no += 1;
        let line_str = String::from_utf8_lossy(&line_buf);
        let trimmed = line_str.trim();
        if sql_buf.is_empty() {
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with('.') {
                run_dot_command(state, trimmed, line_no, out);
                if state.exit_requested.is_some() || (state.bail && state.had_error) {
                    return;
                }
                continue;
            }
            stmt_line = line_no;
        }
        sql_buf.extend_from_slice(&line_buf);
        if !line_buf.ends_with(b"\n") {
            sql_buf.push(b'\n');
        }
        if only_comments(&sql_buf) {
            sql_buf.clear();
            continue;
        }
        let acc_str = String::from_utf8_lossy(&sql_buf).into_owned();
        if state.engine.complete(&acc_str) {
            let batch = std::mem::take(&mut sql_buf);
            run_sql_bytes(state, &batch, stmt_line, out);
            if state.exit_requested.is_some() || (state.bail && state.had_error) {
                return;
            }
        }
    }
    if !sql_buf.is_empty() && !sql_buf.iter().all(|b| b.is_ascii_whitespace()) {
        let batch = std::mem::take(&mut sql_buf);
        run_sql_bytes(state, &batch, stmt_line, out);
    }
}

fn run_command_arg(state: &mut State, cmd: &str, out: &mut impl Write) {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return;
    }
    if trimmed.starts_with('.') {
        run_dot_command(state, trimmed, 1, out);
    } else {
        run_sql_bytes(state, cmd.as_bytes(), 1, out);
    }
}

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let mut mode = OutputMode::List;
    let mut headers = false;
    let mut separator = b"|".to_vec();
    let row_separator = b"\n".to_vec();
    let mut nullvalue = Vec::new();
    let mut bail = false;
    let mut readonly = false;
    let mut init_cmds: Vec<String> = Vec::new();
    let mut positional: Vec<String> = Vec::new();

    let mut i = 0;
    let mut after_dashdash = false;
    while i < raw_args.len() {
        let arg = &raw_args[i];
        if !after_dashdash && arg.starts_with('-') && arg != "-" {
            match arg.as_str() {
                "--" => after_dashdash = true,
                "-batch" => {}
                "-bail" => bail = true,
                "-header" => headers = true,
                "-noheader" => headers = false,
                "-readonly" => readonly = true,
                "-separator" => {
                    i += 1;
                    let Some(v) = raw_args.get(i) else {
                        eprintln!("Error: missing argument for -separator");
                        process::exit(1);
                    };
                    separator = unescape_sep(v);
                }
                "-nullvalue" => {
                    i += 1;
                    let Some(v) = raw_args.get(i) else {
                        eprintln!("Error: missing argument for -nullvalue");
                        process::exit(1);
                    };
                    nullvalue = v.as_bytes().to_vec();
                }
                "-cmd" => {
                    i += 1;
                    let Some(v) = raw_args.get(i) else {
                        eprintln!("Error: missing argument for -cmd");
                        process::exit(1);
                    };
                    init_cmds.push(v.clone());
                }
                "-list" => mode = OutputMode::List,
                "-csv" => mode = OutputMode::Csv,
                "-quote" => mode = OutputMode::Quote,
                "-line" => mode = OutputMode::Line,
                other => {
                    eprintln!("Error: unknown option: {other}");
                    process::exit(1);
                }
            }
        } else {
            positional.push(arg.clone());
        }
        i += 1;
    }

    let db_path = positional.first().map(String::as_str).unwrap_or(":memory:");
    let engine = match Engine::open(db_path, readonly) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("Error: unable to open database \"{db_path}\": {}", e.message);
            process::exit(1);
        }
    };

    let mut state = State {
        engine,
        mode,
        headers,
        separator,
        row_separator,
        nullvalue,
        bail,
        echo: false,
        had_error: false,
        exit_requested: None,
    };

    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for cmd in &init_cmds {
        run_command_arg(&mut state, cmd, &mut out);
        if state.exit_requested.is_some() || (state.bail && state.had_error) {
            break;
        }
    }

    if state.exit_requested.is_none() && !(state.bail && state.had_error) {
        if positional.len() >= 2 {
            for cmd in &positional[1..] {
                run_command_arg(&mut state, cmd, &mut out);
                if state.exit_requested.is_some() || (state.bail && state.had_error) {
                    break;
                }
            }
        } else {
            let stdin = io::stdin();
            run_reader(&mut state, stdin.lock(), &mut out);
        }
    }

    if let Err(e) = out.flush() {
        eprintln!("Error flushing output: {e}");
        state.had_error = true;
    }

    let exit_code = state
        .exit_requested
        .unwrap_or(if state.had_error { 1 } else { 0 });
    let had_close_err = state.engine.close().is_err();
    let _ = io::stderr().flush();
    if exit_code == 0 && had_close_err {
        process::exit(1);
    }
    process::exit(exit_code);
}
