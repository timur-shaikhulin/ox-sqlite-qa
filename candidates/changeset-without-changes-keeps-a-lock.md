**Likelihood:** Feature 1 × Data 3 × Defaults 2 = 6 (`likelihood:low`)
**SQLite version:** 2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985
**ox-sqlite commit:** 475ed050c07a9209a9850140823111cf127604e3
**Found by check:** 6 variant hunt (programs through the Rust API on both engines)
**Refuted by a fresh agent:** attempted and failed (all four methods, a named table, no `BEGIN`, the default busy timeout, SQLite's code: it reads only tables with recorded changes)

## Minimal reproduction

```rust
let c = Connection::open("a.db")?;
c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(id INTEGER PRIMARY KEY, a); INSERT INTO t VALUES(1,1); BEGIN")?;
let other = Connection::open("a.db")?;
c.busy_timeout(Duration::ZERO)?;
other.busy_timeout(Duration::ZERO)?;
let mut session = Session::new(&c)?;
session.attach(None::<&str>)?;
session.changeset_strm(&mut vec![])?; // nothing was recorded: no bytes
println!("{:?}", c.transaction_state(None::<&str>));
println!("{:?}", other.execute("INSERT INTO t VALUES(2,2)", []));
println!("{:?}", c.execute("INSERT INTO t VALUES(3,3)", []));
println!("{:?}", c.execute_batch("COMMIT"));
```

The same with `changeset`, `patchset` and `patchset_strm`, and with `journal_mode=DELETE`. With rusqlite's default busy timeout of 5 s the error 5 comes after those 5 s, and 517 at once.

Kept as the cases `session_without_changes_wal` and `session_without_changes_journal` of `checks/6-hooks-and-sessions` in ox-sqlite-qa.

## Expected (original SQLite)

```
WAL:    changeset of 0 bytes, state None, other writes: ok, this writes: ok, commit: ok
DELETE: changeset of 0 bytes, state None, other writes: ok, this writes: ok, commit: ok
```

## Actual (ox-sqlite)

```
WAL:    changeset of 0 bytes, state Read, other writes: ok, this writes: error 517, commit: ok
DELETE: changeset of 0 bytes, state Read, other writes: error 5, this writes: ok, commit: ok
```

517 is `SQLITE_BUSY_SNAPSHOT`, which a busy timeout does not wait for; 5 is `SQLITE_BUSY`.

## Why a user would hit this

A program that synchronises by sessions asks for the changeset at regular times, often when nothing was recorded. Inside a deferred transaction that has read nothing yet, that call starts a read which lasts until the transaction ends: with a rollback journal others cannot commit meanwhile, and with a write-ahead log the transaction's own first write fails if another connection has written since.

## Suspected area

`Session::changeset` and its three siblings in `ox-rusqlite`: they read the database even when the session has recorded nothing.
