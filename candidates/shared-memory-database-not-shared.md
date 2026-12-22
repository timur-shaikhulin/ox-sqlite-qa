**Likelihood:** Feature 2 × Data 2 × Defaults 2 = 8 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** 777673838b67f50f1b4526739cd6e19484f79033
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (tried: a documented design, `docs/ox-rusqlite.md` says in-memory databases have instances of their own, but the code and `tests/excl.rs` mean to share a named one; harness mistake, the same source runs on both sides; nondeterminism, both original runs agree; a duplicate among the existing issues)

## Minimal reproduction

`rusqlite` is rusqlite 0.37 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
use rusqlite::{Connection, OpenFlags, Result};

fn check(first: &str, second: &str, flags: OpenFlags) -> Result<()> {
    let a = Connection::open_with_flags(first, flags)?;
    a.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (7)")?;
    let b = Connection::open_with_flags(second, flags)?;
    println!("{:?}", b.query_row("SELECT x FROM t", [], |r| r.get::<_, i64>(0)));
    Ok(())
}

fn main() -> Result<()> {
    let f = OpenFlags::default();
    // the memdb VFS
    check("file:/os_shared_memdb?vfs=memdb", "file:/os_shared_memdb?vfs=memdb", f)?;
    // shared cache asked for by the open flag
    let s = f | OpenFlags::SQLITE_OPEN_SHARED_CACHE;
    check("file:os_flag_mem?mode=memory", "file:os_flag_mem?mode=memory", s)?;
    // the same URI parameters in another order
    check("file:os_order?mode=memory&cache=shared", "file:os_order?cache=shared&mode=memory", f)
}
```

CI reruns it from `checks/6-variant-hunt/repro/shared-memory-database-not-shared.sh`.

## Expected (original SQLite)

```
shared_memdb_vfs	7
shared_cache_by_open_flag	7
shared_cache_uri_parameter_order	7
shared_memory_uri.other_param_order	0
```

## Actual (ox-sqlite)

```
shared_memdb_vfs	err(Unknown,1)
shared_cache_by_open_flag	err(Unknown,1)
shared_cache_uri_parameter_order	err(Unknown,1)
shared_memory_uri.other_param_order	err 1
```

(`shared_memory_uri.other_param_order` creates the table through one spelling and runs `SELECT count(*) FROM t` through the other.)

## Why a user would hit this

Tests and in-process caches share one in-memory database between several connections by name. With these spellings the second connection does not see the tables the first one created.

## Suspected area

`Connection::open_c_only` in `crates/ox-rusqlite/src/lib.rs` (by the code, not run): an in-memory database gets a shared instance only when the path starts with `file:` and contains the text `cache=shared`, and the instance is keyed by the whole path string. Anything else gets an instance of its own.
