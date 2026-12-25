**Bug hunter:** OxSmith
**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `e1f47d99e1fa25613e1d73a9a0e873626b8e27c7`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** reproduced with a program of its own; the agent found the reason: the default VFS of ox-sqlite is `unix-excl`, that of the original is `unix`, and a shared database in memory belongs to its VFS. The original built with `unix-excl` as its default answers as ox-sqlite. The documents do not say which VFS is the default.

On Linux `file:q?vfs=unix&mode=memory&cache=shared` and `file:q?mode=memory&cache=shared` are two databases, both empty at first. In the original they are one, because `unix` is its default VFS.

## Minimal reproduction

```rust
let a = rusqlite::Connection::open("file:q?mode=memory&cache=shared")?;
a.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES(1)")?;
let b = rusqlite::Connection::open("file:q?vfs=unix&mode=memory&cache=shared")?;
println!("{:?}", b.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)));
```

Kept as `checks/6-shared-memory/repro/shared-memory-with-the-vfs-named.sh`

## Expected (original SQLite)

```
open_vfs    1 rows, 2 rows, 2 rows | 1 rows, 2 rows, 2 rows
```

## Actual (ox-sqlite)

```
open_vfs    no such table: main.t, -, no such table: main.t | 1 rows, 2 rows, 2 rows
```

## Why a user would hit this

Rarely: a program whose parts build the name differently, one of them with the VFS spelled out.

## Suspected area

The default VFS on Linux.

