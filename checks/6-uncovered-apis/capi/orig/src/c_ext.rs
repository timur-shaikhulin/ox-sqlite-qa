#![allow(non_camel_case_types, non_snake_case, dead_code)]

use libsqlite3_sys::*;
use std::ffi::{c_char, c_int, c_void};

pub const SQLITE_CHECKPOINT_NOOP: c_int = -1;
pub const SQLITE_CHANGEGROUP_CONFIG_PATCHSET: c_int = 1;

pub const SQLITE_CARRAY_INT32: c_int = 0;
pub const SQLITE_CARRAY_INT64: c_int = 1;
pub const SQLITE_CARRAY_DOUBLE: c_int = 2;
pub const SQLITE_CARRAY_TEXT: c_int = 3;
pub const SQLITE_CARRAY_BLOB: c_int = 4;

pub const SQLITE_XFER: c_int = 1;
pub const SQLITE_FINISH: c_int = 2;

pub const SQLITE_SETLK_BLOCK_ON_CONNECT: c_int = 0x01;

pub type XInput = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_int) -> c_int;
pub type XOutput = unsafe extern "C" fn(*mut c_void, *const c_void, c_int) -> c_int;
pub type XFilterTab = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
pub type XFilterIter = unsafe extern "C" fn(*mut c_void, *mut sqlite3_changeset_iter) -> c_int;
pub type XConflict = unsafe extern "C" fn(*mut c_void, c_int, *mut sqlite3_changeset_iter) -> c_int;

extern "C" {
    pub fn sqlite3changeset_apply_v3(
        db: *mut sqlite3,
        nChangeset: c_int,
        pChangeset: *mut c_void,
        xFilter: Option<XFilterIter>,
        xConflict: Option<XConflict>,
        pCtx: *mut c_void,
        ppRebase: *mut *mut c_void,
        pnRebase: *mut c_int,
        flags: c_int,
    ) -> c_int;
    pub fn sqlite3changeset_apply_v3_strm(
        db: *mut sqlite3,
        xInput: Option<XInput>,
        pIn: *mut c_void,
        xFilter: Option<XFilterIter>,
        xConflict: Option<XConflict>,
        pCtx: *mut c_void,
        ppRebase: *mut *mut c_void,
        pnRebase: *mut c_int,
        flags: c_int,
    ) -> c_int;

    pub fn sqlite3changegroup_config(pGrp: *mut sqlite3_changegroup, op: c_int, pArg: *mut c_void) -> c_int;
    pub fn sqlite3changegroup_add_change(pGrp: *mut sqlite3_changegroup, pIter: *mut sqlite3_changeset_iter) -> c_int;
    pub fn sqlite3changegroup_change_begin(pGrp: *mut sqlite3_changegroup, eOp: c_int, zTab: *const c_char, bIndirect: c_int, pzErr: *mut *mut c_char) -> c_int;
    pub fn sqlite3changegroup_change_int64(pGrp: *mut sqlite3_changegroup, bNew: c_int, iCol: c_int, iVal: i64) -> c_int;
    pub fn sqlite3changegroup_change_null(pGrp: *mut sqlite3_changegroup, bNew: c_int, iCol: c_int) -> c_int;
    pub fn sqlite3changegroup_change_double(pGrp: *mut sqlite3_changegroup, bNew: c_int, iCol: c_int, fVal: f64) -> c_int;
    pub fn sqlite3changegroup_change_text(pGrp: *mut sqlite3_changegroup, bNew: c_int, iCol: c_int, pVal: *const c_char, nVal: c_int) -> c_int;
    pub fn sqlite3changegroup_change_blob(pGrp: *mut sqlite3_changegroup, bNew: c_int, iCol: c_int, pVal: *const c_void, nVal: c_int) -> c_int;
    pub fn sqlite3changegroup_change_finish(pGrp: *mut sqlite3_changegroup, bDiscard: c_int, pzErr: *mut *mut c_char) -> c_int;

    pub fn sqlite3_carray_bind(pStmt: *mut sqlite3_stmt, i: c_int, aData: *mut c_void, nData: c_int, mFlags: c_int, xDel: isize) -> c_int;
    pub fn sqlite3_carray_bind_v2(
        pStmt: *mut sqlite3_stmt,
        i: c_int,
        aData: *mut c_void,
        nData: c_int,
        mFlags: c_int,
        xDel: Option<unsafe extern "C" fn(*mut c_void)>,
        pDel: *mut c_void,
    ) -> c_int;

    pub fn sqlite3_prepare(db: *mut sqlite3, zSql: *const c_char, nByte: c_int, ppStmt: *mut *mut sqlite3_stmt, pzTail: *mut *const c_char) -> c_int;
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
    pub fn sqlite3_result_str(ctx: *mut sqlite3_context, pStr: *mut sqlite3_str, eOwn: c_int);
    pub fn sqlite3_setlk_timeout(db: *mut sqlite3, ms: c_int, flags: c_int) -> c_int;
}
