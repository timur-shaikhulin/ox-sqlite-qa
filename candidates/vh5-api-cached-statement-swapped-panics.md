**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared the quoted lines with the CI output, read the probe and the drop of a cached statement on both sides, and asked whether rusqlite leaves this undefined (see the debug build below). It did not run anything again. The bug stood.

## Minimal reproduction

`CachedStatement` gives a `&mut Statement`, so safe code can put another statement into it, one that `prepare` made. When the `CachedStatement` is dropped, ox-rusqlite panics.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
let c = Connection::open_in_memory()?;
let mut a = c.prepare_cached("SELECT 1")?;
let old = std::mem::replace(&mut *a, c.prepare("SELECT 2")?);
drop(old);
let x: i64 = a.query_row([], |r| r.get(0))?; // 2
drop(a);                                     // ox-rusqlite: panics
let mut a = c.prepare_cached("SELECT 1")?;
let y: i64 = a.query_row([], |r| r.get(0))?; // 1
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-5/repro/api-cached-statement-swapped-panics.sh`; it runs the case `cached_statement_swapped` of the check's probe.

## Expected (original SQLite)

Each line is a case and its value. `unwinds(...)` is a panic with its message.

```
cached_statement_swapped	"2 1"
```

## Actual (ox-sqlite)

```
cached_statement_swapped	unwinds(a cached statement's SQL)
```

The original was built in release mode, as cargo does for a program that is shipped. By rusqlite's code (`cache_stmt` in `src/cache.rs`) a debug build has a `debug_assert!` at this place and would panic too; its message calls this a "bug in statement cache code". No case ran a debug build.

## Why a user would hit this

A helper that takes `&mut Statement` and prepares it again with other SQL (`*stmt = conn.prepare(..)?`) is called with a cached statement. This works in rusqlite's release builds. With ox-rusqlite the program panics at the end of the scope. If it is unwinding already, a second panic in a drop ends the process. That last part was not run.

## Suspected area

By the code, not run: `Drop for CachedStatement` in `crates/ox-rusqlite/src/lib.rs` has `stmt.cache_key.take().expect("a cached statement's SQL")`. Only `prepare_cached` sets the key. rusqlite does not keep a statement without a key and finalizes it.

Related, but not the same:

- #155 (closed) was about a text that the statement cache kept twice.
