**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `777673838b67f50f1b4526739cd6e19484f79033`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (compared with the source of `Connection::path` in rusqlite 0.37, checked the probe, the docs and existing issues)

## Minimal reproduction

```rust
use rusqlite::{Connection, Result}; // `rusqlite` is ox-rusqlite under that name
use std::os::unix::ffi::OsStrExt;

fn main() -> Result<()> {
    let c = Connection::open(std::ffi::OsStr::from_bytes(b"n\xff.db"))?;
    c.execute_batch("CREATE TABLE t(x)")?;
    match c.path() {
        None => println!("path=None"),
        Some(s) => println!("path=Some(exists={})", std::path::Path::new(s).exists()),
    }
    Ok(())
}
```

CI reruns it from `checks/6-variant-hunt/repro/path-non-utf8-name.sh`.

## Expected (original SQLite)

Case `path_of_non_utf8_name` (rusqlite over the original):

```
path=None
```

## Actual (ox-sqlite)

Case `path_of_non_utf8_name`:

```
path=Some(exists=false)
```

## Why a user would hit this

On Unix, a program that opens a file whose name is not UTF-8 and then uses `Connection::path()` (to copy, delete or reopen the database) gets the name of a file that does not exist, where rusqlite says there is no printable path.

## Suspected area

By the code, not run: `Connection::with` in `crates/ox-rusqlite/src/lib.rs` stores the file name with `to_string_lossy`; rusqlite uses `to_str().ok()`.
