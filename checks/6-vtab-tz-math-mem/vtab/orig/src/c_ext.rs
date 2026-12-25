#![allow(dead_code, non_camel_case_types)]
use libsqlite3_sys::*;
use std::ffi::{c_char, c_int, c_void};

extern "C" {
    pub fn sqlite3_create_module(
        db: *mut sqlite3,
        zName: *const c_char,
        p: *const sqlite3_module,
        pClientData: *mut c_void,
    ) -> c_int;
}
