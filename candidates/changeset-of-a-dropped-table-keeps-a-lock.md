**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** 2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985
**ox-sqlite commit:** 92a0470cbd698812d4404bcd9a37878d480af940
**Found by check:** 6 variant hunt (programs through the Rust API on both engines)
**Refuted by a fresh agent:** attempted and failed (attached by name or all tables, BEGIN and SAVEPOINT, the table made again after the error; `changeset`, `patchset` and `diff`)

## Minimal reproduction

```rust
let (c, other) = (Connection::open("a.db")?, Connection::open("a.db")?);
other.busy_timeout(std::time::Duration::ZERO)?;
c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY); CREATE TABLE gone(x PRIMARY KEY)")?;
let mut session = Session::new(&c)?;
session.attach(None::<&str>)?;
c.execute_batch("INSERT INTO gone VALUES(1); DROP TABLE gone")?;
assert!(session.changeset().is_err()); // "database schema has changed", in both
c.execute_batch("BEGIN")?;
assert!(session.changeset().is_err()); // the same again, in both
println!("{:?}", c.transaction_state(None::<&str>)?);
println!("{:?}", other.execute("INSERT INTO t VALUES(2)", []));
```

Kept as the case `session_of_a_dropped_table` of `checks/6-hooks-and-sessions` in ox-sqlite-qa.

## Expected (original SQLite)

```
None
Ok(1)
```

## Actual (ox-sqlite)

```
Read
Err(... "database is locked")
```

## Why a user would hit this

Once a session that recorded changes of a table has given this error because the table was dropped, it gives it for every later call, in both, also when the table is made again. A program that goes on asking it, inside a transaction it has not yet used, holds the file's read lock until that transaction ends, so other connections cannot commit in rollback-journal mode, and in WAL mode a checkpoint cannot finish. A first call inside the transaction keeps that lock in the original too.

## Suspected area

`Session::changeset`, `Session::patchset` and `Session::diff` in `ox-rusqlite`: they take the lock to read before the library's call, also where that call reads nothing because the session has ended.

## Harness output

```
DIFF	session_of_a_dropped_table	changeset: error 17, in BEGIN: error 17, state None, other writes: ok	changeset: error 17, in BEGIN: error 17, state Read, other writes: error 5
```
