**Likelihood:** Feature 1 × Data 3 × Defaults 2 = 6 (`likelihood:low`)
**SQLite version:** SQLITE_VERSION
**ox-sqlite commit:** OX_COMMIT
**Found by check:** 6 variant hunt (programs through the Rust API on both engines)
**Refuted by a fresh agent:** REFUTED

## Minimal reproduction

```rust
let c = Connection::open("a.db")?;
c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(id INTEGER PRIMARY KEY, a); INSERT INTO t VALUES(1,1); BEGIN")?;
let other = Connection::open("a.db")?;
let mut session = Session::new(&c)?;
session.attach(None::<&str>)?;
session.changeset_strm(&mut vec![])?; // nothing was recorded: no bytes
c.transaction_state(None::<&str>)?;
other.execute("INSERT INTO t VALUES(2,2)", [])?;
c.execute("INSERT INTO t VALUES(3,3)", [])?;
```

The same with `changeset`, `patchset` and `patchset_strm`, and with `journal_mode=DELETE` (busy timeout 0 on both).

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

A program that synchronises by sessions asks for the changeset at regular times, often when there is none. Inside a transaction that has read nothing yet, that call now starts a read which lasts until the transaction ends: with a rollback journal others cannot write meanwhile, and with a write-ahead log the transaction's own first write fails if another connection has written since.

## Suspected area

`Session::changeset` and its three siblings in `ox-rusqlite`: they read the database even when the session is empty.
