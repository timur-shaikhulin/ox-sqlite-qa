**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 1 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: undefined behaviour in the original (its text forbids changing the variable while another thread uses SQLite; the probe has one thread, and the third connection is opened after the change), a documented limit, a duplicate.

## Minimal reproduction

`PRAGMA temp_store_directory` sets a directory for the whole process in SQLite. In ox-rusqlite only the connections of the same database file see it. This is an excerpt of the probe; `rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
let a = Connection::open("a.db")?;
let b = Connection::open("b.db")?;
a.execute_batch("PRAGMA temp_store_directory='DIR/tmp'")?;
// PRAGMA temp_store_directory, read on a, on b, and on
let c = Connection::open(":memory:")?; // opened after the change
```

Kept as `checks/6-variant-hunt-4/repro/temp-store-directory-one-instance.sh`; it runs the case `temp_store_directory_of_other_connection` of the check's probe.

## Expected (original SQLite)

The result of setting it, then the value read on `a`, `b` and `c`, then the result of a statement that needs a temporary file on `b` and the directories of the temporary files seen (none on either side).

```
temp_store_directory_of_other_connection	ok DIR/tmp DIR/tmp DIR/tmp ok,[]
```

## Actual (ox-sqlite)

```
temp_store_directory_of_other_connection	ok DIR/tmp err(Query returned no rows) err(Query returned no rows) ok,[]
```

CI does not show where a temporary file of `b` or `c` would go, only that they do not know the directory.

## Why a user would hit this

A program on a machine with a small `/tmp` sets the directory once, on its first connection, and expects it to hold for all databases. The pragma is deprecated, and the variable `SQLITE_TMPDIR` is the usual way, so this is rare.

## Suspected area

By the code: `sqlite3_temp_directory` is a global variable in C. Each library instance of ox-sqlite has its own copy, and ox-rusqlite gives each database file an instance.
