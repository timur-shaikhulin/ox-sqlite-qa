**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 3 × Defaults 2 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared the quoted lines with the CI output, read the twelve programs and both APIs, looked in the README, the documents and the changelog for a rusqlite version, and compared the items with rusqlite 0.43.0 and with #150. It did not run anything again. The bug stood.

## Minimal reproduction

Twelve small programs compile with rusqlite 0.44.0 and not with ox-rusqlite. The most common one is a type of the program's own that can be stored: `ToSql::to_sql` has another signature in 0.44.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
use rusqlite::types::{Assign, ToSql};
use rusqlite::{Connection, Result};

struct Seconds(i64);
impl ToSql for Seconds {
    fn to_sql(&self, a: Assign) -> Result<()> {
        a.assign_int(self.0)
    }
}
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

What is missing or different, one program each:

| Case | rusqlite 0.44.0 | ox-rusqlite |
| --- | --- | --- |
| `compile_to_sql_of_own_type` | `ToSql::to_sql(&self, a: Assign) -> Result<()>` | `to_sql(&self) -> Result<ToSqlOutput>`, no `types::Assign` |
| `compile_virtual_table` | `unsafe` traits `VTab` and `VTabCursor`, the structs `sqlite3_vtab` and `sqlite3_vtab_cursor`, names as `&str`, `open(&self)`, `filter` with `Option<&CStr>` | safe traits, no such structs, names as `&[u8]`, `open(&mut self)`, `filter` with `Option<&str>` |
| `compile_named_parameters_by_value` | `&[(":a", 1), (":b", 2)]` as parameters | only references as values |
| `compile_question_mark_on_io_error` | `?` turns `std::io::Error` into `rusqlite::Error` | no such conversion |
| `compile_question_mark_on_json_error` | `?` turns `serde_json::Error` into `rusqlite::Error` | no such conversion |
| `compile_extended_code_type` | `ffi::Error::extended_code` is a `NonZeroI32` | `i32` |
| `compile_c_string_as_value` | `CString` and `&'static CStr` can be stored | they cannot |
| `compile_jiff` | the feature `jiff` is for jiff 1 | for jiff 0.2 |
| `compile_match_on_serialized_data` | `serialize::Data` can be matched by its two variants | `#[non_exhaustive]` |
| `compile_match_on_constraint_operator` | `vtab::IndexConstraintOp` can be matched by its variants | `#[non_exhaustive]` |
| `compile_limit_of_ctes` | `Limit::SQLITE_LIMIT_CTES` | missing |
| `compile_config_vdbe_trace` | `DbConfig::SQLITE_DBCONFIG_VDBE_TRACE` | missing |

`pragma_values_not_supported` compiles on both sides. It calls `pragma_update(None, "user_version", ..)` with a NULL, a blob, a `ZeroBlob` and a `None`. The error's text is another one, because 0.44 makes it in `Assign`.

Kept as `checks/6-variant-hunt-5/repro/api-older-than-rusqlite-044.sh`; it runs the cases `compile_to_sql_of_own_type`, `compile_virtual_table`, `compile_named_parameters_by_value`, `compile_question_mark_on_io_error`, `compile_question_mark_on_json_error`, `compile_extended_code_type`, `compile_c_string_as_value`, `compile_jiff`, `compile_match_on_serialized_data`, `compile_match_on_constraint_operator`, `compile_limit_of_ctes`, `compile_config_vdbe_trace` and `pragma_values_not_supported` of the check's probe.

## Expected (original SQLite)

Each line is a case and what the program prints.

```
compile_to_sql_of_own_type	Seconds(6) 
compile_virtual_table	1 
compile_named_parameters_by_value	3 
compile_question_mark_on_io_error	true Some(SystemIoFailure) 
compile_question_mark_on_json_error	EOF while parsing an object at line 1 column 1 
compile_extended_code_type	2067 
compile_c_string_as_value	text潮瑷 
compile_jiff	2024-02-29 
compile_match_on_serialized_data	8192 
compile_match_on_constraint_operator	greater 
compile_limit_of_ctes	50000 1 
compile_config_vdbe_trace	Err(SqliteFailure(Error { code: Unknown, extended_code: 1 }, None)) 
pragma_values_not_supported	err(SqliteFailure 21: Unsupported value "NULL") ; err(SqliteFailure 21: Unsupported value "BLOB") ; err(SqliteFailure 21: Unsupported value "BLOB") ; err(SqliteFailure 21: Unsupported value "NULL")
```

## Actual (ox-sqlite)

```
compile_to_sql_of_own_type	does not compile: error[E0050]: method `to_sql` has 2 parameters but the declaration in trait `ox_rusqlite::ToSql::to_sql` has 1 error[E0432]: unresolved import `rusqlite::types::Assign` 
compile_virtual_table	does not compile: error[E0199]: implementing the trait `VTabCursor` is not unsafe error[E0199]: implementing the trait `VTab` is not unsafe error[E0432]: unresolved imports `rusqlite::vtab::sqlite3_vtab`, `rusqlite::vtab::sqlite3_vtab_cursor` 
compile_named_parameters_by_value	does not compile: error[E0277]: the trait bound `&[(&str, {integer}); 2]: Params` is not satisfied 
compile_question_mark_on_io_error	does not compile: error[E0277]: `?` couldn't convert the error to `ox_rusqlite::Error` 
compile_question_mark_on_json_error	does not compile: error[E0277]: `?` couldn't convert the error to `ox_rusqlite::Error` 
compile_extended_code_type	does not compile: error[E0599]: no method named `get` found for type `i32` in the current scope 
compile_c_string_as_value	does not compile: error[E0277]: the trait bound `CStr: ToSql` is not satisfied error[E0277]: the trait bound `CString: ToSql` is not satisfied 
compile_jiff	does not compile: error[E0277]: the trait bound `jiff::civil::Date: FromSql` is not satisfied error[E0277]: the trait bound `jiff::civil::Date: ToSql` is not satisfied 
compile_match_on_serialized_data	does not compile: error[E0004]: non-exhaustive patterns: `_` not covered 
compile_match_on_constraint_operator	does not compile: error[E0004]: non-exhaustive patterns: `&_` not covered 
compile_limit_of_ctes	does not compile: error[E0599]: no variant, associated function, or constant named `SQLITE_LIMIT_CTES` found for enum `ox_rusqlite::limits::Limit` in the current scope 
compile_config_vdbe_trace	does not compile: error[E0599]: no variant, associated function, or constant named `SQLITE_DBCONFIG_VDBE_TRACE` found for enum `ox_rusqlite::config::DbConfig` in the current scope 
pragma_values_not_supported	err(SqliteFailure 21: Unsupported value "Null") ; err(SqliteFailure 21: Unsupported value "Blob([1, 2])") ; err(SqliteFailure 21: Unsupported value "ZeroBlob(5)") ; err(SqliteFailure 21: Unsupported value "Null")
```

With `compile_config_vdbe_trace` rusqlite compiles and the call then fails when it runs. Only the missing name is the difference here.

With `compile_c_string_as_value` the program compiles with rusqlite, but the text it prints is not the one it stored (`one` and `two`): rusqlite itself garbles it. Only the missing trait is the difference here.

## Why a user would hit this

A project on the current rusqlite follows the README and changes one line in its `Cargo.toml`. If it stores a type of its own, or uses `?` on a file or JSON error in a function that returns `rusqlite::Result`, it no longer compiles. The documents promise otherwise and name no version of rusqlite:

- README.md: "a program written for rusqlite switches by one line in its `Cargo.toml`" and "If your project already uses rusqlite, it can try the safe translation without changing its code"
- docs/ox-rusqlite.md: "If you know rusqlite, you know this API. Moving an existing project is usually a matter of renaming the dependency"

Most items hit only programs written for 0.44, so the score has 2 for the defaults. By the code, not run, the three items named under "Suspected area" as the crate's own hit programs for rusqlite 0.43 too. The program `control_compile_basic` (open, execute, `params!`, `query_row`) prints the same on both sides.

## Suspected area

By the code, not run: the differences in `crates/ox-rusqlite/src/lib.rs` have two sources.

- **The API of rusqlite 0.43.0.** `platform/data.lock` pins `rusqlite-0.43.0.crate`. That version has the same `to_sql(&self) -> Result<ToSqlOutput>`, jiff 0.2, `extended_code` as a C `int` and the same text for unsupported pragma values. It has no conversion from I/O and JSON errors, no C strings as values, no `&[(S, T); N]` as parameters, no `SQLITE_LIMIT_CTES` and no `SQLITE_DBCONFIG_VDBE_TRACE`. In the virtual table traits the names as `&[u8]`, `open` with `&mut self` and `filter` with `Option<&str>` are from 0.43 too.
- **ox-rusqlite's own.** `serialize::Data` and `vtab::IndexConstraintOp` are not `#[non_exhaustive]` in 0.43.0 either. `VTab` and `VTabCursor` are `unsafe` traits there too, and `sqlite3_vtab` and `sqlite3_vtab_cursor` are exported. The errors that CI shows for `compile_virtual_table` are about just these two things: the traits are safe and the structs are missing.

In rusqlite 0.44.0 the items are in `src/types/to_sql.rs`, `src/types/assign.rs`, `src/vtab/mod.rs`, `src/params.rs`, `src/error.rs`, `src/limits.rs`, `src/config.rs` and `src/serialize.rs`.

The section "Differences from rusqlite" names some differences that touch this: no raw pointers, `on_conflict` without a handle, and the types of 13 `ffi` constants. It names none of the items above. The missing structs of a virtual table are near to "No raw pointers. Whatever needs one is not available", but the document names neither them nor the safe traits.

Related, but not the same:

- #150 (accepted in part) lists `trace::config_log`, `trace::log`, `ffi::code_to_str` and 13 `ffi` constants, compared with rusqlite 0.43. None of the items above is in it.
- #149 (closed) is about texts and codes of other errors.
