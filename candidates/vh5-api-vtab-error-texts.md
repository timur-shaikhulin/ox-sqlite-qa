**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared all 15 pairs with the CI output, read the probe and the code that stores these errors on both sides, and compared the cases with #155. It did not run anything again. The bug stood.

## Minimal reproduction

A virtual table of the program returns an error from one of its methods. The code is the same on both sides, the message is not, in three situations: the error's text is empty or has a NUL in it, a `column` sets a value and then returns the code 18 or 7 without a text, and `IndexInfo::rhs_value` is asked for a constraint that does not exist.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// in the table's best_index, open, filter, next, rowid, insert ...
return Err(Error::ModuleError(String::new()));    // module_*_empty
return Err(Error::ModuleError("a\0b".to_string())); // module_*_nul

// in the cursor's column
ctx.set_result("already set")?;
return Err(Error::SqliteFailure(ffi::Error::new(18), None)); // module_column_toobig, 7: _nomem

// in best_index
info.rhs_value(9)?; // module_rhs_out_of_range
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

The cases `module_X_empty` and `module_X_nul` fail in the method X. `connect` is the table's creation and `write` its insert, update and delete.

Kept as `checks/6-variant-hunt-5/repro/api-vtab-error-texts.sh`; it runs the cases `module_connect_empty`, `module_plan_empty`, `module_open_empty`, `module_filter_empty`, `module_next_empty`, `module_rowid_empty`, `module_write_empty`, `module_plan_nul`, `module_open_nul`, `module_filter_nul`, `module_next_nul`, `module_write_nul`, `module_column_toobig`, `module_column_nomem` and `module_rhs_out_of_range` of the check's probe.

## Expected (original SQLite)

Each line is a case and what its statements gave: the creation (`made=`), `SELECT` of all columns, `SELECT` of the rowid and so on. The brackets list the calls the module noted.

```
module_connect_empty	made=err(SqliteFailure 1: vtable constructor failed: v) ; err(SqliteFailure 1: no such table: v) ; err(SqliteFailure 1: no such table: v) ; () ; [] ; () ; [] ; () ; []
module_plan_empty	made=() ; err(SqliteFailure 1: SQL logic error) ; err(SqliteFailure 1: SQL logic error) ; () ; [] ; () ; [destroy | table dropped] ; () ; []
module_open_empty	made=() ; err(SqliteFailure 1: SQL logic error) ; err(SqliteFailure 1: SQL logic error) ; () ; [] ; () ; [destroy | table dropped] ; () ; []
module_filter_empty	made=() ; err(SqliteFailure 1: SQL logic error) ; err(SqliteFailure 1: SQL logic error) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_next_empty	made=() ; Integer(1),Text("r1"),Integer(1) err(SqliteFailure 1: SQL logic error) ; err(SqliteFailure 1: SQL logic error) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_rowid_empty	made=() ; err(SqliteFailure 1: SQL logic error) ; Integer(2) Integer(3) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_write_empty	made=() ; err(SqliteFailure 1: SQL logic error) ; [insert Null,Null,Integer(5),Text([120]),Blob([0])] ; err(SqliteFailure 1: SQL logic error) ; [insert Null,Integer(9),Integer(5),Null,Null] ; err(SqliteFailure 1: SQL logic error) ; [insert Null,Null,Integer(5),Null,Null] ; err(SqliteFailure 1: SQL logic error) ; [update Integer(2)/false,Integer(2)/false,Integer(2)/false,Text([121])/false,Null/false | cursor dropped] ; err(SqliteFailure 1: SQL logic error) ; [update Integer(2)/false,Integer(8)/false,Integer(2)/false,Text([114, 50])/false,Null/false | cursor dropped] ; err(SqliteFailure 1: SQL logic error) ; [delete Integer(3) | cursor dropped] ; err(SqliteFailure 1: SQL logic error) ; [delete Integer(1) | cursor dropped] ; 0 ; [] ; () ; [destroy | table dropped] ; () ; []
module_plan_nul	made=() ; err(SqliteFailure 1: SQL logic error) ; err(SqliteFailure 1: SQL logic error) ; () ; [] ; () ; [destroy | table dropped] ; () ; []
module_open_nul	made=() ; err(SqliteFailure 1: SQL logic error) ; err(SqliteFailure 1: SQL logic error) ; () ; [] ; () ; [destroy | table dropped] ; () ; []
module_filter_nul	made=() ; err(SqliteFailure 1: SQL logic error) ; err(SqliteFailure 1: SQL logic error) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_next_nul	made=() ; Integer(1),Text("r1"),Integer(1) err(SqliteFailure 1: SQL logic error) ; err(SqliteFailure 1: SQL logic error) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_write_nul	made=() ; err(SqliteFailure 1: SQL logic error) ; [insert Null,Null,Integer(5),Text([120]),Blob([0])] ; err(SqliteFailure 1: SQL logic error) ; [insert Null,Integer(9),Integer(5),Null,Null] ; err(SqliteFailure 1: SQL logic error) ; [insert Null,Null,Integer(5),Null,Null] ; err(SqliteFailure 1: SQL logic error) ; [update Integer(2)/false,Integer(2)/false,Integer(2)/false,Text([121])/false,Null/false | cursor dropped] ; err(SqliteFailure 1: SQL logic error) ; [update Integer(2)/false,Integer(8)/false,Integer(2)/false,Text([114, 50])/false,Null/false | cursor dropped] ; err(SqliteFailure 1: SQL logic error) ; [delete Integer(3) | cursor dropped] ; err(SqliteFailure 1: SQL logic error) ; [delete Integer(1) | cursor dropped] ; 0 ; [] ; () ; [destroy | table dropped] ; () ; []
module_column_toobig	made=() ; err(SqliteFailure 18: string or blob too big) ; err(SqliteFailure 18: string or blob too big) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_column_nomem	made=() ; err(SqliteFailure 7: out of memory) ; err(SqliteFailure 7: out of memory) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_rhs_out_of_range	made=() ; err(SqliteFailure 1: bad parameter or other API misuse) ; err(SqliteFailure 1: bad parameter or other API misuse) ; () ; [] ; () ; [destroy | table dropped] ; () ; []
```

## Actual (ox-sqlite)

```
module_connect_empty	made=err(SqliteFailure 1: ) ; err(SqliteFailure 1: no such table: v) ; err(SqliteFailure 1: no such table: v) ; () ; [] ; () ; [] ; () ; []
module_plan_empty	made=() ; err(SqliteFailure 1: ) ; err(SqliteFailure 1: ) ; () ; [] ; () ; [destroy | table dropped] ; () ; []
module_open_empty	made=() ; err(SqliteFailure 1: ) ; err(SqliteFailure 1: ) ; () ; [] ; () ; [destroy | table dropped] ; () ; []
module_filter_empty	made=() ; err(SqliteFailure 1: ) ; err(SqliteFailure 1: ) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_next_empty	made=() ; Integer(1),Text("r1"),Integer(1) err(SqliteFailure 1: ) ; err(SqliteFailure 1: ) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_rowid_empty	made=() ; err(SqliteFailure 1: ) ; Integer(2) Integer(3) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_write_empty	made=() ; err(SqliteFailure 1: ) ; [insert Null,Null,Integer(5),Text([120]),Blob([0])] ; err(SqliteFailure 1: ) ; [insert Null,Integer(9),Integer(5),Null,Null] ; err(SqliteFailure 1: ) ; [insert Null,Null,Integer(5),Null,Null] ; err(SqliteFailure 1: ) ; [update Integer(2)/false,Integer(2)/false,Integer(2)/false,Text([121])/false,Null/false | cursor dropped] ; err(SqliteFailure 1: ) ; [update Integer(2)/false,Integer(8)/false,Integer(2)/false,Text([114, 50])/false,Null/false | cursor dropped] ; err(SqliteFailure 1: ) ; [delete Integer(3) | cursor dropped] ; err(SqliteFailure 1: ) ; [delete Integer(1) | cursor dropped] ; 0 ; [] ; () ; [destroy | table dropped] ; () ; []
module_plan_nul	made=() ; err(SqliteFailure 1: ab) ; err(SqliteFailure 1: ab) ; () ; [] ; () ; [destroy | table dropped] ; () ; []
module_open_nul	made=() ; err(SqliteFailure 1: ab) ; err(SqliteFailure 1: ab) ; () ; [] ; () ; [destroy | table dropped] ; () ; []
module_filter_nul	made=() ; err(SqliteFailure 1: ab) ; err(SqliteFailure 1: ab) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_next_nul	made=() ; Integer(1),Text("r1"),Integer(1) err(SqliteFailure 1: ab) ; err(SqliteFailure 1: ab) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_write_nul	made=() ; err(SqliteFailure 1: ab) ; [insert Null,Null,Integer(5),Text([120]),Blob([0])] ; err(SqliteFailure 1: ab) ; [insert Null,Integer(9),Integer(5),Null,Null] ; err(SqliteFailure 1: ab) ; [insert Null,Null,Integer(5),Null,Null] ; err(SqliteFailure 1: ab) ; [update Integer(2)/false,Integer(2)/false,Integer(2)/false,Text([121])/false,Null/false | cursor dropped] ; err(SqliteFailure 1: ab) ; [update Integer(2)/false,Integer(8)/false,Integer(2)/false,Text([114, 50])/false,Null/false | cursor dropped] ; err(SqliteFailure 1: ab) ; [delete Integer(3) | cursor dropped] ; err(SqliteFailure 1: ab) ; [delete Integer(1) | cursor dropped] ; 0 ; [] ; () ; [destroy | table dropped] ; () ; []
module_column_toobig	made=() ; err(SqliteFailure 18: already set) ; err(SqliteFailure 18: already set) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_column_nomem	made=() ; err(SqliteFailure 7: already set) ; err(SqliteFailure 7: already set) ; () ; [cursor dropped | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_rhs_out_of_range	made=() ; err(SqliteFailure 1: 9 is out of range) ; err(SqliteFailure 1: 9 is out of range) ; () ; [] ; () ; [destroy | table dropped] ; () ; []
```

- Empty text: SQLite's own message (`SQL logic error`, or `vtable constructor failed: v`) with rusqlite, an empty message with ox-rusqlite.
- Text with a NUL: SQLite's own message with rusqlite, `ab` with ox-rusqlite.
- Too big and out of memory: with ox-rusqlite the message is `already set`, the value that `column` had set before it failed. It is no error text at all. The probe always sets a value first; a `column` that fails without having set one was not tried.
- `rhs_value(9)`: `bad parameter or other API misuse` with rusqlite, `9 is out of range` with ox-rusqlite.

The cases with an ordinary text (`module_plan_text`, `module_filter_text`, `module_column_text` and so on) are the same on both sides.

## Why a user would hit this

A module passes on the text of another library's error, which can be empty. The user then sees an error with no words instead of `SQL logic error`. A cursor's `column` that sets a value and then fails for size shows the value as the error. Programs that compare the message are rare.

## Suspected area

By the code, not run, all in `crates/ox-rusqlite/src/lib.rs`:

- `vtab_error` always stores the text and removes a NUL from it. In rusqlite 0.44.0 `set_err_msg` (`src/vtab/mod.rs`) gives no message for such a text: SQLite's string functions return nothing for an empty one, and rusqlite's own writer (`src/util/sqlite3_str.rs`) refuses one with a NUL, an error that `set_err_msg` drops.
- The function `constructor` stores an empty text too. It drops one with a NUL, as rusqlite does (`module_connect_nul` is the same on both sides).
- `column_error` sets the code only and leaves the text out for `TOOBIG` and `NOMEM`. rusqlite's `result_error` calls `sqlite3_result_error_toobig` and `sqlite3_result_error_nomem`, which set the message too.
- `IndexInfo::rhs_value` makes its own text for an index that is out of range.

rusqlite 0.43.0, which `platform/data.lock` pins, stores an empty text as it is, so by its code the `_empty` cases would give an empty message there too. For a NUL it puts the sign `␀` in its place, which is neither of the two results above. For the codes 18 and 7 and for `rhs_value` its code is as in 0.44.0.

Related, but not the same:

- #155 (closed) was the error code of a virtual table's `column` that fails with a text. That stays fixed: `module_column_code_text` is the same on both sides.
