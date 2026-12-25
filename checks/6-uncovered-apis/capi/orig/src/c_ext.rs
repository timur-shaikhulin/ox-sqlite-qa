#![allow(non_camel_case_types, non_snake_case, dead_code)]

use libsqlite3_sys::*;
use std::ffi::{c_char, c_int, c_uint, c_void};

pub enum sqlite3_session {}
pub enum sqlite3_changeset_iter {}
pub enum sqlite3_changegroup {}
pub enum sqlite3_rebaser {}
pub enum sqlite3_snapshot {}

pub const SQLITE_CHANGESETSTART_INVERT: c_int = 0x0002;
pub const SQLITE_CHANGESETAPPLY_NOSAVEPOINT: c_int = 0x0001;
pub const SQLITE_CHANGESETAPPLY_INVERT: c_int = 0x0002;
pub const SQLITE_CHANGESETAPPLY_IGNORENOOP: c_int = 0x0004;
pub const SQLITE_CHANGESETAPPLY_FKNOACTION: c_int = 0x0008;

pub const SQLITE_CHANGESET_DATA: c_int = 1;
pub const SQLITE_CHANGESET_NOTFOUND: c_int = 2;
pub const SQLITE_CHANGESET_CONFLICT: c_int = 3;
pub const SQLITE_CHANGESET_CONSTRAINT: c_int = 4;
pub const SQLITE_CHANGESET_FOREIGN_KEY: c_int = 5;

pub const SQLITE_CHANGESET_OMIT: c_int = 0;
pub const SQLITE_CHANGESET_REPLACE: c_int = 1;
pub const SQLITE_CHANGESET_ABORT: c_int = 2;

pub const SQLITE_SESSION_CONFIG_STRMSIZE: c_int = 1;
pub const SQLITE_SESSION_OBJCONFIG_SIZE: c_int = 1;
pub const SQLITE_SESSION_OBJCONFIG_ROWID: c_int = 2;
pub const SQLITE_CHANGEGROUP_CONFIG_PATCHSET: c_int = 1;

pub const SQLITE_INSERT: c_int = 18;
pub const SQLITE_DELETE: c_int = 9;
pub const SQLITE_UPDATE: c_int = 23;

pub const SQLITE_CHECKPOINT_NOOP: c_int = -1;
pub const SQLITE_CHECKPOINT_PASSIVE: c_int = 0;
pub const SQLITE_CHECKPOINT_FULL: c_int = 1;
pub const SQLITE_CHECKPOINT_RESTART: c_int = 2;
pub const SQLITE_CHECKPOINT_TRUNCATE: c_int = 3;

pub const SQLITE_SERIALIZE_NOCOPY: c_uint = 0x001;
pub const SQLITE_DESERIALIZE_FREEONCLOSE: c_uint = 1;
pub const SQLITE_DESERIALIZE_RESIZEABLE: c_uint = 2;
pub const SQLITE_DESERIALIZE_READONLY: c_uint = 4;

pub const SQLITE_CARRAY_INT32: c_int = 0;
pub const SQLITE_CARRAY_INT64: c_int = 1;
pub const SQLITE_CARRAY_DOUBLE: c_int = 2;
pub const SQLITE_CARRAY_TEXT: c_int = 3;
pub const SQLITE_CARRAY_BLOB: c_int = 4;

pub const SQLITE_PREPARE_PERSISTENT: c_uint = 0x01;
pub const SQLITE_PREPARE_NORMALIZE: c_uint = 0x02;
pub const SQLITE_PREPARE_NO_VTAB: c_uint = 0x04;

pub const SQLITE_COPY: c_int = 0;
pub const SQLITE_XFER: c_int = 1;
pub const SQLITE_FINISH: c_int = 2;

pub const SQLITE_STATUS_MEMORY_USED: c_int = 0;
pub const SQLITE_SETLK_BLOCK_ON_CONNECT: c_int = 0x01;

pub type XInput = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_int) -> c_int;
pub type XOutput = unsafe extern "C" fn(*mut c_void, *const c_void, c_int) -> c_int;
pub type XFilterTab = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
pub type XFilterIter = unsafe extern "C" fn(*mut c_void, *mut sqlite3_changeset_iter) -> c_int;
pub type XConflict = unsafe extern "C" fn(*mut c_void, c_int, *mut sqlite3_changeset_iter) -> c_int;

extern "C" {
    // Session & Changeset & Rebaser
    pub fn sqlite3session_config(op: c_int, pArg: *mut c_void) -> c_int;
    pub fn sqlite3session_create(db: *mut sqlite3, zDb: *const c_char, ppSession: *mut *mut sqlite3_session) -> c_int;
    pub fn sqlite3session_delete(pSession: *mut sqlite3_session);
    pub fn sqlite3session_table_filter(
        pSession: *mut sqlite3_session,
        xFilter: Option<XFilterTab>,
        pCtx: *mut c_void,
    );
    pub fn sqlite3session_attach(pSession: *mut sqlite3_session, zTab: *const c_char) -> c_int;
    pub fn sqlite3session_changeset(pSession: *mut sqlite3_session, pnChangeset: *mut c_int, ppChangeset: *mut *mut c_void) -> c_int;
    pub fn sqlite3session_changeset_strm(pSession: *mut sqlite3_session, xOutput: Option<XOutput>, pOut: *mut c_void) -> c_int;
    pub fn sqlite3session_patchset(pSession: *mut sqlite3_session, pnPatchset: *mut c_int, ppPatchset: *mut *mut c_void) -> c_int;
    pub fn sqlite3session_patchset_strm(pSession: *mut sqlite3_session, xOutput: Option<XOutput>, pOut: *mut c_void) -> c_int;
    pub fn sqlite3session_enable(pSession: *mut sqlite3_session, bEnable: c_int) -> c_int;
    pub fn sqlite3session_indirect(pSession: *mut sqlite3_session, bIndirect: c_int) -> c_int;
    pub fn sqlite3session_isempty(pSession: *mut sqlite3_session) -> c_int;
    pub fn sqlite3session_memory_used(pSession: *mut sqlite3_session) -> i64;
    pub fn sqlite3session_object_config(pSession: *mut sqlite3_session, op: c_int, pArg: *mut c_void) -> c_int;
    pub fn sqlite3session_changeset_size(pSession: *mut sqlite3_session) -> i64;
    pub fn sqlite3session_diff(pSession: *mut sqlite3_session, zFromDb: *const c_char, zTbl: *const c_char, pzErrMsg: *mut *mut c_char) -> c_int;

    pub fn sqlite3changeset_start(pp: *mut *mut sqlite3_changeset_iter, nChangeset: c_int, pChangeset: *mut c_void) -> c_int;
    pub fn sqlite3changeset_start_v2(pp: *mut *mut sqlite3_changeset_iter, nChangeset: c_int, pChangeset: *mut c_void, flags: c_int) -> c_int;
    pub fn sqlite3changeset_start_strm(pp: *mut *mut sqlite3_changeset_iter, xInput: Option<XInput>, pIn: *mut c_void) -> c_int;
    pub fn sqlite3changeset_start_v2_strm(pp: *mut *mut sqlite3_changeset_iter, xInput: Option<XInput>, pIn: *mut c_void, flags: c_int) -> c_int;
    pub fn sqlite3changeset_next(pIter: *mut sqlite3_changeset_iter) -> c_int;
    pub fn sqlite3changeset_op(pIter: *mut sqlite3_changeset_iter, pzTab: *mut *const c_char, pnCol: *mut c_int, pOp: *mut c_int, pbIndirect: *mut c_int) -> c_int;
    pub fn sqlite3changeset_pk(pIter: *mut sqlite3_changeset_iter, pabPK: *mut *mut u8, pnCol: *mut c_int) -> c_int;
    pub fn sqlite3changeset_old(pIter: *mut sqlite3_changeset_iter, iVal: c_int, ppValue: *mut *mut sqlite3_value) -> c_int;
    pub fn sqlite3changeset_new(pIter: *mut sqlite3_changeset_iter, iVal: c_int, ppValue: *mut *mut sqlite3_value) -> c_int;
    pub fn sqlite3changeset_conflict(pIter: *mut sqlite3_changeset_iter, iVal: c_int, ppValue: *mut *mut sqlite3_value) -> c_int;
    pub fn sqlite3changeset_fk_conflicts(pIter: *mut sqlite3_changeset_iter, pnOut: *mut c_int) -> c_int;
    pub fn sqlite3changeset_finalize(pIter: *mut sqlite3_changeset_iter) -> c_int;

    pub fn sqlite3changeset_invert(nIn: c_int, pIn: *const c_void, pnOut: *mut c_int, ppOut: *mut *mut c_void) -> c_int;
    pub fn sqlite3changeset_invert_strm(xInput: Option<XInput>, pIn: *mut c_void, xOutput: Option<XOutput>, pOut: *mut c_void) -> c_int;
    pub fn sqlite3changeset_concat(nA: c_int, pA: *mut c_void, nB: c_int, pB: *mut c_void, pnOut: *mut c_int, ppOut: *mut *mut c_void) -> c_int;
    pub fn sqlite3changeset_concat_strm(xInputA: Option<XInput>, pInA: *mut c_void, xInputB: Option<XInput>, pInB: *mut c_void, xOutput: Option<XOutput>, pOut: *mut c_void) -> c_int;

    pub fn sqlite3changeset_apply(
        db: *mut sqlite3,
        nChangeset: c_int,
        pChangeset: *mut c_void,
        xFilter: Option<XFilterTab>,
        xConflict: Option<XConflict>,
        pCtx: *mut c_void,
    ) -> c_int;
    pub fn sqlite3changeset_apply_strm(
        db: *mut sqlite3,
        xInput: Option<XInput>,
        pIn: *mut c_void,
        xFilter: Option<XFilterTab>,
        xConflict: Option<XConflict>,
        pCtx: *mut c_void,
    ) -> c_int;
    pub fn sqlite3changeset_apply_v2(
        db: *mut sqlite3,
        nChangeset: c_int,
        pChangeset: *mut c_void,
        xFilter: Option<XFilterTab>,
        xConflict: Option<XConflict>,
        pCtx: *mut c_void,
        ppRebase: *mut *mut c_void,
        pnRebase: *mut c_int,
        flags: c_int,
    ) -> c_int;
    pub fn sqlite3changeset_apply_v2_strm(
        db: *mut sqlite3,
        xInput: Option<XInput>,
        pIn: *mut c_void,
        xFilter: Option<XFilterTab>,
        xConflict: Option<XConflict>,
        pCtx: *mut c_void,
        ppRebase: *mut *mut c_void,
        pnRebase: *mut c_int,
        flags: c_int,
    ) -> c_int;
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

    pub fn sqlite3changegroup_new(pp: *mut *mut sqlite3_changegroup) -> c_int;
    pub fn sqlite3changegroup_config(pGrp: *mut sqlite3_changegroup, op: c_int, pArg: *mut c_void) -> c_int;
    pub fn sqlite3changegroup_schema(pGrp: *mut sqlite3_changegroup, db: *mut sqlite3, zDb: *const c_char) -> c_int;
    pub fn sqlite3changegroup_add(pGrp: *mut sqlite3_changegroup, nData: c_int, pData: *mut c_void) -> c_int;
    pub fn sqlite3changegroup_add_change(pGrp: *mut sqlite3_changegroup, pIter: *mut sqlite3_changeset_iter) -> c_int;
    pub fn sqlite3changegroup_output(pGrp: *mut sqlite3_changegroup, pnData: *mut c_int, ppData: *mut *mut c_void) -> c_int;
    pub fn sqlite3changegroup_add_strm(pGrp: *mut sqlite3_changegroup, xInput: Option<XInput>, pIn: *mut c_void) -> c_int;
    pub fn sqlite3changegroup_output_strm(pGrp: *mut sqlite3_changegroup, xOutput: Option<XOutput>, pOut: *mut c_void) -> c_int;
    pub fn sqlite3changegroup_delete(pGrp: *mut sqlite3_changegroup);

    pub fn sqlite3changegroup_change_begin(pGrp: *mut sqlite3_changegroup, eOp: c_int, zTab: *const c_char, bIndirect: c_int, pzErr: *mut *mut c_char) -> c_int;
    pub fn sqlite3changegroup_change_int64(pGrp: *mut sqlite3_changegroup, bNew: c_int, iCol: c_int, iVal: i64) -> c_int;
    pub fn sqlite3changegroup_change_null(pGrp: *mut sqlite3_changegroup, bNew: c_int, iCol: c_int) -> c_int;
    pub fn sqlite3changegroup_change_double(pGrp: *mut sqlite3_changegroup, bNew: c_int, iCol: c_int, fVal: f64) -> c_int;
    pub fn sqlite3changegroup_change_text(pGrp: *mut sqlite3_changegroup, bNew: c_int, iCol: c_int, pVal: *const c_char, nVal: c_int) -> c_int;
    pub fn sqlite3changegroup_change_blob(pGrp: *mut sqlite3_changegroup, bNew: c_int, iCol: c_int, pVal: *const c_void, nVal: c_int) -> c_int;
    pub fn sqlite3changegroup_change_finish(pGrp: *mut sqlite3_changegroup, bDiscard: c_int, pzErr: *mut *mut c_char) -> c_int;

    pub fn sqlite3rebaser_create(ppNew: *mut *mut sqlite3_rebaser) -> c_int;
    pub fn sqlite3rebaser_configure(p: *mut sqlite3_rebaser, nRebase: c_int, pRebase: *const c_void) -> c_int;
    pub fn sqlite3rebaser_rebase(p: *mut sqlite3_rebaser, nIn: c_int, pIn: *const c_void, pnOut: *mut c_int, ppOut: *mut *mut c_void) -> c_int;
    pub fn sqlite3rebaser_rebase_strm(p: *mut sqlite3_rebaser, xInput: Option<XInput>, pIn: *mut c_void, xOutput: Option<XOutput>, pOut: *mut c_void) -> c_int;
    pub fn sqlite3rebaser_delete(p: *mut sqlite3_rebaser);

    // Preupdate, WAL, Carray, Snapshot, Serialize, Misc
    pub fn sqlite3_preupdate_hook(
        db: *mut sqlite3,
        xPreUpdate: Option<unsafe extern "C" fn(*mut c_void, *mut sqlite3, c_int, *const c_char, *const c_char, i64, i64)>,
        pCtx: *mut c_void,
    ) -> *mut c_void;
    pub fn sqlite3_preupdate_old(db: *mut sqlite3, idx: c_int, ppValue: *mut *mut sqlite3_value) -> c_int;
    pub fn sqlite3_preupdate_new(db: *mut sqlite3, idx: c_int, ppValue: *mut *mut sqlite3_value) -> c_int;
    pub fn sqlite3_preupdate_count(db: *mut sqlite3) -> c_int;
    pub fn sqlite3_preupdate_depth(db: *mut sqlite3) -> c_int;
    pub fn sqlite3_preupdate_blobwrite(db: *mut sqlite3) -> c_int;

    pub fn sqlite3_wal_hook(
        db: *mut sqlite3,
        xCallback: Option<unsafe extern "C" fn(*mut c_void, *mut sqlite3, *const c_char, c_int) -> c_int>,
        pArg: *mut c_void,
    ) -> *mut c_void;
    pub fn sqlite3_wal_autocheckpoint(db: *mut sqlite3, nFrame: c_int) -> c_int;
    pub fn sqlite3_wal_checkpoint(db: *mut sqlite3, zDb: *const c_char) -> c_int;
    pub fn sqlite3_wal_checkpoint_v2(db: *mut sqlite3, zDb: *const c_char, eMode: c_int, pnLog: *mut c_int, pnCkpt: *mut c_int) -> c_int;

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

    pub fn sqlite3_snapshot_get(db: *mut sqlite3, zSchema: *const c_char, ppSnapshot: *mut *mut sqlite3_snapshot) -> c_int;
    pub fn sqlite3_snapshot_open(db: *mut sqlite3, zSchema: *const c_char, pSnapshot: *mut sqlite3_snapshot) -> c_int;
    pub fn sqlite3_snapshot_recover(db: *mut sqlite3, zDb: *const c_char) -> c_int;
    pub fn sqlite3_snapshot_cmp(p1: *mut sqlite3_snapshot, p2: *mut sqlite3_snapshot) -> c_int;
    pub fn sqlite3_snapshot_free(pSnapshot: *mut sqlite3_snapshot);

    pub fn sqlite3_serialize(db: *mut sqlite3, zSchema: *const c_char, piSize: *mut i64, mFlags: c_uint) -> *mut u8;
    pub fn sqlite3_deserialize(db: *mut sqlite3, zSchema: *const c_char, pData: *mut u8, szDb: i64, szBuf: i64, mFlags: c_uint) -> c_int;

    pub fn sqlite3_changes64(db: *mut sqlite3) -> i64;
    pub fn sqlite3_total_changes64(db: *mut sqlite3) -> i64;
    pub fn sqlite3_set_last_insert_rowid(db: *mut sqlite3, iRowid: i64);
    pub fn sqlite3_error_offset(db: *mut sqlite3) -> c_int;
    pub fn sqlite3_system_errno(db: *mut sqlite3) -> c_int;
    pub fn sqlite3_db_cacheflush(db: *mut sqlite3) -> c_int;
    pub fn sqlite3_overload_function(db: *mut sqlite3, zFuncName: *const c_char, nArg: c_int) -> c_int;
    pub fn sqlite3_stmt_isexplain(pStmt: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_stmt_explain(pStmt: *mut sqlite3_stmt, eMode: c_int) -> c_int;
    pub fn sqlite3_stmt_busy(pStmt: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_stmt_readonly(pStmt: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_column_database_name(pStmt: *mut sqlite3_stmt, N: c_int) -> *const c_char;
    pub fn sqlite3_column_table_name(pStmt: *mut sqlite3_stmt, N: c_int) -> *const c_char;
    pub fn sqlite3_column_origin_name(pStmt: *mut sqlite3_stmt, N: c_int) -> *const c_char;
    pub fn sqlite3_column_value(pStmt: *mut sqlite3_stmt, iCol: c_int) -> *mut sqlite3_value;
    pub fn sqlite3_prepare(db: *mut sqlite3, zSql: *const c_char, nByte: c_int, ppStmt: *mut *mut sqlite3_stmt, pzTail: *mut *const c_char) -> c_int;
    pub fn sqlite3_prepare_v3(db: *mut sqlite3, zSql: *const c_char, nByte: c_int, prepFlags: c_uint, ppStmt: *mut *mut sqlite3_stmt, pzTail: *mut *const c_char) -> c_int;
    pub fn sqlite3_expired(pStmt: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_context_db_handle(ctx: *mut sqlite3_context) -> *mut sqlite3;
    pub fn sqlite3_db_handle(pStmt: *mut sqlite3_stmt) -> *mut sqlite3;
    pub fn sqlite3_aggregate_count(ctx: *mut sqlite3_context) -> c_int;
    pub fn sqlite3_result_str(ctx: *mut sqlite3_context, pStr: *mut sqlite3_str, eOwn: c_int);
    pub fn sqlite3_soft_heap_limit(N: c_int);
    pub fn sqlite3_status(op: c_int, pCurrent: *mut c_int, pHighwater: *mut c_int, resetFlag: c_int) -> c_int;
    pub fn sqlite3_compileoption_get(N: c_int) -> *const c_char;
    pub fn sqlite3_setlk_timeout(db: *mut sqlite3, ms: c_int, flags: c_int) -> c_int;
}
