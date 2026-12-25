**Bug hunter:** OxSmith
**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `e1f47d99e1fa25613e1d73a9a0e873626b8e27c7`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: reproduced with a program of its own against two builds of the original. The agent added that it needs connections whose main databases differ: two connections of one file (or of one shared database in memory) do share what they attach.

A database in memory that the connections of a process share by its name (`file:m?mode=memory&cache=shared`, `file::memory:?cache=shared`, `file:/m?vfs=memdb`) is not shared when one of them reaches it by `ATTACH` and their main databases differ. `ATTACH` succeeds, and the connection has an empty database of its own: no error, and what the other one wrote is not there. What this connection writes, nobody else sees.

`docs/ox-rusqlite.md` says that a shared in-memory database "cannot be attached to a connection of another one". It does not say that the attempt succeeds and gives an empty database.

## Minimal reproduction

```rust
let uri = "file:m?mode=memory&cache=shared";
let a = rusqlite::Connection::open(uri)?;
a.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES(1)")?;
let b = rusqlite::Connection::open("b.db")?;
b.execute("ATTACH ?1 AS m", [uri])?; // succeeds on both sides
println!("{:?}", b.query_row("SELECT count(*) FROM m.t", [], |r| r.get::<_, i64>(0)));
```

In the check a case is `WAY_NAMES`. `attach`: both connections attach the database; `opened`: the first has it open and the second attaches it; `attached`: the other way round. For each pair of names it prints what the second connection sees of the first's row, what the first sees after the second has written one, and what is left when the first is closed.

Kept as `checks/6-shared-memory/repro/attached-shared-memory-is-not-shared.sh`

## Expected (original SQLite)

```
opened_same    1 rows, 2 rows, 2 rows | 1 rows, 2 rows, 2 rows | 1 rows, 2 rows, 2 rows | 1 rows, 2 rows, 2 rows
```

## Actual (ox-sqlite)

```
opened_same    no such table: m.t, -, no such table: m.t | no such table: m.t, -, no such table: m.t | no such table: m.t, -, no such table: m.t | no such table: m.t, -, no such table: m.t
```

## Why a user would hit this

A program that keeps a cache or session tables in a shared database in memory and attaches it to each connection of its file. With one file it works; with a second database file the connections silently work on different caches.

## Suspected area

`ox-rusqlite`, how a connection finds the instance of SQLite that has a shared database in memory: opening looks for it by name, `ATTACH` does not.

