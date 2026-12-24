**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 8 real projects (building rusqlite_migration, whose `examples/async` uses tokio-rusqlite-new)
**Refuted by a fresh agent:** yes, it stands; the reviewer corrected how a user gets here and why the compiler gives these errors

## Minimal reproduction

A program that keeps a copy of a name and uses it in another thread. It is the only thing that `tokio-rusqlite-new` 0.17.0 does with one (`src/lib.rs`, lines 244 and 271), and that crate does not compile with ox-rusqlite for this reason.

```rust
use rusqlite::{Connection, Name, OpenFlags, Result};

fn open_in_thread(vfs: impl Name) -> Result<Connection> {
    let vfs = vfs.as_cstr()?.to_owned();
    std::thread::spawn(move || {
        Connection::open_in_memory_with_flags_and_vfs(OpenFlags::default(), vfs.as_c_str())
    })
    .join()
    .unwrap()
}

fn main() -> Result<()> {
    let db = open_in_thread("unix")?;
    let n: i64 = db.query_row("SELECT 40 + 2", [], |r| r.get(0))?;
    println!("{n}");
    Ok(())
}
```

`rusqlite` is rusqlite 0.43.0 over SQLite 3.55.0 for the expected output, and `ox-rusqlite` under the same name for the actual one.

Kept as `checks/8-real-projects/repro/name-to-owned.sh`.

## Expected (original SQLite)

```
42
exit 0
```

## Actual (ox-sqlite)

```
does not compile:
error[E0310]: the parameter type `impl Name` may not live long enough
error[E0597]: `vfs` does not live long enough
error[E0658]: use of unstable library feature `str_as_str`
```

## Why a user would hit this

A program uses `tokio-rusqlite-new`, a wrapper for asynchronous code, and replaces rusqlite by ox-rusqlite in the whole dependency tree, the wrapper included (the README's one line does not reach it). The build stops in the wrapper, even if the program never names a VFS. `tokio-rusqlite` 0.10.0 compiles, and its 14 tests pass.

"Differences from rusqlite" in `docs/ox-rusqlite.md` does not name this.

## Suspected area

By the code, not run: `Name::as_cstr` in `crates/ox-rusqlite/src/lib.rs` returns `Result<Cow<'_, CStr>>`. In rusqlite 0.43.0 (`src/util/mod.rs`) it returns `Result<Named<'_>>`, a type that is not `Clone` and derefs to `CStr`. So `.to_owned()` makes a `CString` there, and here another `Cow`, whose type still borrows from the local variable `vfs`. The thread needs `'static`, hence E0597 and E0310; the `+ 'static` that the compiler suggests would not cure E0597. `Cow` has no `as_c_str`, so the call reaches the unstable `CStr::as_c_str` (E0658).

rusqlite's trait also asks for `Debug` (`Name: Debug + Copy`), ox-rusqlite's only for `Copy`: a generic function that prints a `Name` with `{:?}` should not compile either. That was not run.
