**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 1 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: VFS mismatch, a probe opening the wrong path, the documented differences, and other failing opens. rusqlite 0.44 adds SQLITE_OPEN_EXRESCODE before the open; ox-rusqlite passes flags.bits() unchanged and calls extended_result_codes only in Connection::with. 1550 = 14 | 6<<8 is SQLITE_CANTOPEN_SYMLINK.

## Minimal reproduction

With `SQLITE_OPEN_NOFOLLOW`, SQLite refuses to open a database through a symbolic link. Both refuse it, but the extended error code differs.

`rusqlite` is rusqlite 0.44 for the expected output and `ox-rusqlite` (under the same name) for the actual one. Run it in an empty directory.

```rust
use rusqlite::{Connection, OpenFlags, Result};

fn main() -> Result<()> {
    Connection::open("a.db")?
        .execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1), (2);")?;
    std::os::unix::fs::symlink("a.db", "b.db").unwrap();

    let flags = OpenFlags::default() | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    match Connection::open_with_flags("b.db", flags) {
        Ok(_) => println!("link: opened"),
        Err(e) => println!("link: {:?} {:?}", e.sqlite_error_code(), e.sqlite_extended_error_code()),
    }
    let c = Connection::open_with_flags("a.db", flags)?;
    println!("file: {}", c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?);
    Ok(())
}
```

Kept as `checks/6-variant-hunt-3/repro/open-error-without-extended-code.sh`; it runs the case `symlink_nofollow_flag` of the check's probe.

## Expected (original SQLite)

```
symlink_nofollow_flag	link=open:err(CannotOpen,1550) file=2
```

## Actual (ox-sqlite)

```
symlink_nofollow_flag	link=open:err(CannotOpen,14) file=2
```

1550 is `SQLITE_CANTOPEN_SYMLINK`, 14 is the plain `SQLITE_CANTOPEN`.

## Why a user would hit this

A program that opens files from a place it does not trust uses `SQLITE_OPEN_NOFOLLOW` and looks at `sqlite_extended_error_code()` to tell "this is a symbolic link" from "the file is missing or not allowed". Here it cannot tell them apart. The link is still refused.

## Suspected area

By the code, not run: `Connection::open_c_only` and `open_in` in `crates/ox-rusqlite/src/lib.rs` pass the caller's flags to the open call unchanged. The extended codes are turned on only after the open has succeeded (`Connection::with`). rusqlite adds `SQLITE_OPEN_EXRESCODE` to the flags before it opens (`InnerConnection::open_with_flags`), "to have a better diagnostic if a failure happens". So every error of the open call itself should come without its extended code. Only the case above was tested; the check's other failing opens (a directory, a missing parent directory, a file of mode 0000, a loop of links) give 14 on both sides.
