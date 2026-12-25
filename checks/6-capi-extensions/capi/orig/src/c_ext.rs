#![allow(non_camel_case_types, non_snake_case, dead_code)]

use libsqlite3_sys::*;
use std::ffi::{c_char, c_int, c_void};

pub const SQLITE_UTF8_ZT: i32 = 16;

#[repr(C)]
pub struct fts5_tokenizer_v2 {
    pub iVersion: c_int,
    pub xCreate: Option<
        unsafe extern "C" fn(
            *mut c_void,
            *mut *const c_char,
            c_int,
            *mut *mut Fts5Tokenizer,
        ) -> c_int,
    >,
    pub xDelete: Option<unsafe extern "C" fn(*mut Fts5Tokenizer)>,
    pub xTokenize: Option<
        unsafe extern "C" fn(
            *mut Fts5Tokenizer,
            *mut c_void,
            c_int,
            *const c_char,
            c_int,
            *const c_char,
            c_int,
            Option<
                unsafe extern "C" fn(
                    *mut c_void,
                    c_int,
                    *const c_char,
                    c_int,
                    c_int,
                    c_int,
                ) -> c_int,
            >,
        ) -> c_int,
    >,
}

#[repr(C)]
pub struct Fts5ApiV2 {
    pub base: fts5_api,
    pub xCreateTokenizer_v2: Option<
        unsafe extern "C" fn(
            *mut fts5_api,
            *const c_char,
            *mut c_void,
            *mut fts5_tokenizer_v2,
            Option<unsafe extern "C" fn(*mut c_void)>,
        ) -> c_int,
    >,
    pub xFindTokenizer_v2: Option<
        unsafe extern "C" fn(
            *mut fts5_api,
            *const c_char,
            *mut *mut c_void,
            *mut *mut fts5_tokenizer_v2,
        ) -> c_int,
    >,
}

#[repr(C)]
pub struct Fts5ExtensionApiV3 {
    pub base: Fts5ExtensionApi,
    pub xColumnLocale: Option<
        unsafe extern "C" fn(
            *mut Fts5Context,
            c_int,
            *mut *const c_char,
            *mut c_int,
        ) -> c_int,
    >,
    pub xTokenize_v2: Option<
        unsafe extern "C" fn(
            *mut Fts5Context,
            *const c_char,
            c_int,
            *const c_char,
            c_int,
            *mut c_void,
            Option<
                unsafe extern "C" fn(
                    *mut c_void,
                    c_int,
                    *const c_char,
                    c_int,
                    c_int,
                    c_int,
                ) -> c_int,
            >,
        ) -> c_int,
    >,
}

extern "C" {
    pub fn sqlite3_open16(filename: *const c_void, ppDb: *mut *mut sqlite3) -> c_int;
    pub fn sqlite3_errmsg16(db: *mut sqlite3) -> *const c_void;
    pub fn sqlite3_complete16(sql: *const c_void) -> c_int;
    pub fn sqlite3_prepare16(
        db: *mut sqlite3,
        zSql: *const c_void,
        nByte: c_int,
        ppStmt: *mut *mut sqlite3_stmt,
        pzTail: *mut *const c_void,
    ) -> c_int;
    pub fn sqlite3_prepare16_v2(
        db: *mut sqlite3,
        zSql: *const c_void,
        nByte: c_int,
        ppStmt: *mut *mut sqlite3_stmt,
        pzTail: *mut *const c_void,
    ) -> c_int;
    pub fn sqlite3_prepare16_v3(
        db: *mut sqlite3,
        zSql: *const c_void,
        nByte: c_int,
        prepFlags: u32,
        ppStmt: *mut *mut sqlite3_stmt,
        pzTail: *mut *const c_void,
    ) -> c_int;
    pub fn sqlite3_normalized_sql(pStmt: *mut sqlite3_stmt) -> *const c_char;
    pub fn sqlite3_bind_text16(
        stmt: *mut sqlite3_stmt,
        idx: c_int,
        val: *const c_void,
        n: c_int,
        del: Option<unsafe extern "C" fn(*mut c_void)>,
    ) -> c_int;
    pub fn sqlite3_column_text16(stmt: *mut sqlite3_stmt, iCol: c_int) -> *const c_void;
    pub fn sqlite3_column_bytes16(stmt: *mut sqlite3_stmt, iCol: c_int) -> c_int;
    pub fn sqlite3_column_name16(stmt: *mut sqlite3_stmt, N: c_int) -> *const c_void;
    pub fn sqlite3_column_decltype16(stmt: *mut sqlite3_stmt, N: c_int) -> *const c_void;
    pub fn sqlite3_column_database_name16(stmt: *mut sqlite3_stmt, N: c_int) -> *const c_void;
    pub fn sqlite3_column_table_name16(stmt: *mut sqlite3_stmt, N: c_int) -> *const c_void;
    pub fn sqlite3_column_origin_name16(stmt: *mut sqlite3_stmt, N: c_int) -> *const c_void;
    pub fn sqlite3_value_text16(v: *mut sqlite3_value) -> *const c_void;
    pub fn sqlite3_value_text16le(v: *mut sqlite3_value) -> *const c_void;
    pub fn sqlite3_value_text16be(v: *mut sqlite3_value) -> *const c_void;
    pub fn sqlite3_value_bytes16(v: *mut sqlite3_value) -> c_int;
    pub fn sqlite3_result_text16(
        ctx: *mut sqlite3_context,
        val: *const c_void,
        n: c_int,
        del: Option<unsafe extern "C" fn(*mut c_void)>,
    );
    pub fn sqlite3_result_text16le(
        ctx: *mut sqlite3_context,
        val: *const c_void,
        n: c_int,
        del: Option<unsafe extern "C" fn(*mut c_void)>,
    );
    pub fn sqlite3_result_text16be(
        ctx: *mut sqlite3_context,
        val: *const c_void,
        n: c_int,
        del: Option<unsafe extern "C" fn(*mut c_void)>,
    );
    pub fn sqlite3_result_error16(
        ctx: *mut sqlite3_context,
        val: *const c_void,
        n: c_int,
    );
    pub fn sqlite3_create_function(
        db: *mut sqlite3,
        zFunctionName: *const c_char,
        nArg: c_int,
        eTextRep: c_int,
        pApp: *mut c_void,
        xFunc: Option<unsafe extern "C" fn(*mut sqlite3_context, c_int, *mut *mut sqlite3_value)>,
        xStep: Option<unsafe extern "C" fn(*mut sqlite3_context, c_int, *mut *mut sqlite3_value)>,
        xFinal: Option<unsafe extern "C" fn(*mut sqlite3_context)>,
    ) -> c_int;
    pub fn sqlite3_create_function16(
        db: *mut sqlite3,
        zFunctionName: *const c_void,
        nArg: c_int,
        eTextRep: c_int,
        pApp: *mut c_void,
        xFunc: Option<unsafe extern "C" fn(*mut sqlite3_context, c_int, *mut *mut sqlite3_value)>,
        xStep: Option<unsafe extern "C" fn(*mut sqlite3_context, c_int, *mut *mut sqlite3_value)>,
        xFinal: Option<unsafe extern "C" fn(*mut sqlite3_context)>,
    ) -> c_int;
    pub fn sqlite3_create_collation(
        db: *mut sqlite3,
        zName: *const c_char,
        eTextRep: c_int,
        pArg: *mut c_void,
        xCompare: Option<
            unsafe extern "C" fn(
                *mut c_void,
                c_int,
                *const c_void,
                c_int,
                *const c_void,
            ) -> c_int,
        >,
    ) -> c_int;
    pub fn sqlite3_create_collation16(
        db: *mut sqlite3,
        zName: *const c_void,
        eTextRep: c_int,
        pArg: *mut c_void,
        xCompare: Option<
            unsafe extern "C" fn(
                *mut c_void,
                c_int,
                *const c_void,
                c_int,
                *const c_void,
            ) -> c_int,
        >,
    ) -> c_int;
    pub fn sqlite3_collation_needed16(
        db: *mut sqlite3,
        pArg: *mut c_void,
        xCollNeeded: Option<
            unsafe extern "C" fn(
                *mut c_void,
                *mut sqlite3,
                c_int,
                *const c_void,
            ),
        >,
    ) -> c_int;
    pub fn sqlite3_str_truncate(pStr: *mut sqlite3_str, N: c_int);
    pub fn sqlite3_str_free(pStr: *mut sqlite3_str);
    pub fn sqlite3_db_status64(
        db: *mut sqlite3,
        op: c_int,
        pCurrent: *mut sqlite3_int64,
        pHighwater: *mut sqlite3_int64,
        resetFlg: c_int,
    ) -> c_int;
}
