**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared the three pairs with the CI output, read the probe and both sides of `set_idx_str`, `set_idx_cstr` and `filter`, and looked for an older issue. It did not run anything again. The bug stood.

## Minimal reproduction

A virtual table's `best_index` gives the plan a text, and `filter` gets it back. With ox-rusqlite three texts arrive otherwise.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// best_index, one of:
drop(info.set_idx_str(""));      // module_index_text_empty
info.set_idx_cstr(c"\xff\xfe");  // module_index_text_not_utf8
drop(info.set_idx_str("a\0b"));  // module_index_text_with_nul: the result is ignored

// the cursor
fn filter(&mut self, idx_num: c_int, idx_str: ..., args: &Filters<'_>) -> Result<()> {
    // prints idx_num and idx_str
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-5/repro/api-vtab-index-text.sh`; it runs the cases `module_index_text_not_utf8`, `module_index_text_empty` and `module_index_text_with_nul` of the check's probe.

## Expected (original SQLite)

Each line is a case and what its statements gave. The first bracket says what `filter` got.

```
module_index_text_not_utf8	made=() ; Integer(1),Text("r1"),Integer(1) Integer(2),Text("r2"),Integer(2) Integer(3),Text("r3"),Integer(3) ; Integer(2) Integer(3) ; () ; [filter 0 Some("\\xff\\xfe") | cursor dropped | filter 0 Some("\\xff\\xfe") | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_index_text_empty	made=() ; Integer(1),Text("r1"),Integer(1) Integer(2),Text("r2"),Integer(2) Integer(3),Text("r3"),Integer(3) ; Integer(2) Integer(3) ; () ; [filter 0 None | cursor dropped | filter 0 None | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_index_text_with_nul	made=() ; Integer(1),Text("r1"),Integer(1) Integer(2),Text("r2"),Integer(2) Integer(3),Text("r3"),Integer(3) ; Integer(2) Integer(3) ; () ; [filter 0 None | cursor dropped | filter 0 None | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
```

## Actual (ox-sqlite)

```
module_index_text_not_utf8	made=() ; Integer(1),Text("r1"),Integer(1) Integer(2),Text("r2"),Integer(2) Integer(3),Text("r3"),Integer(3) ; Integer(2) Integer(3) ; () ; [filter 0 None | cursor dropped | filter 0 None | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_index_text_empty	made=() ; Integer(1),Text("r1"),Integer(1) Integer(2),Text("r2"),Integer(2) Integer(3),Text("r3"),Integer(3) ; Integer(2) Integer(3) ; () ; [filter 0 Some("") | cursor dropped | filter 0 Some("") | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
module_index_text_with_nul	made=() ; Integer(1),Text("r1"),Integer(1) Integer(2),Text("r2"),Integer(2) Integer(3),Text("r3"),Integer(3) ; Integer(2) Integer(3) ; () ; [filter 0 Some("ab") | cursor dropped | filter 0 Some("ab") | cursor dropped] ; () ; [destroy | table dropped] ; () ; []
```

- Empty: `None` with rusqlite, `Some("")` with ox-rusqlite.
- Not UTF-8: rusqlite gives the two bytes, ox-rusqlite gives `None`. The text is lost without an error.
- With a NUL: `None` with rusqlite, `Some("ab")` with ox-rusqlite. By the code, rusqlite's `set_idx_str` returns an error here, which the probe ignores. A `best_index` that passes it on with `?` would fail with rusqlite; that was not run. In ox-rusqlite the function returns nothing.

An ordinary text arrives alike (`module_index_text_twice` is the same on both sides). The rows are the same here because the probe's table does not use the text.

## Why a user would hit this

A module builds a text from the constraints it can use, and for none of them the text is empty. Its `filter` takes `None` as "scan everything" and picks another plan when it gets `Some("")`. The other two cases are rarer still: `set_idx_str` takes only a `&str` and `set_idx_cstr` only a `&'static CStr`, so a text that is not UTF-8 is a constant in the program. Most modules use the number or a short ASCII text.

## Suspected area

By the code, not run, in `crates/ox-rusqlite/src/lib.rs`: `xFilter` in `create_module` turns the text into a `&str` and drops it if that fails (`s.to_str().ok()`), since `VTabCursor::filter` takes `Option<&str>`. In rusqlite 0.44.0 it takes `Option<&CStr>`. `IndexInfo::set_idx_str` removes a NUL and keeps an empty text. In rusqlite 0.44.0 it returns a `Result`: for an empty text SQLite's string functions give no text, and one with a NUL is refused by rusqlite's own writer (`src/util/sqlite3_str.rs`).

rusqlite 0.43.0, which `platform/data.lock` pins, is different here too. By its code an empty text arrives as `Some("")`, as in ox-rusqlite, a NUL is replaced by the sign `␀`, and a text that is not UTF-8 arrives as a `&str` without a check.

Related, but not the same:

- A separate report of the same check, on programs written for rusqlite 0.44, lists the other signature of `filter` among the items that do not compile. Here the program compiles for each side and gets another text.
- Another report of the same check is about the messages of a virtual table's errors.
