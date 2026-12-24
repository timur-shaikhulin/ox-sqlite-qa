**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 1 = 2 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared the quoted lines with the CI output, read the probe and both implementations, compared the case with #147, and searched the documents and ox-rusqlite's tests for a decision. It found the test named below, but no document or issue that accepts the difference. It did not run anything again. The bug stood.

## Minimal reproduction

A transaction with `DropBehavior::Panic` is committed, and the commit fails because of a deferred foreign key. rusqlite panics when the transaction is then dropped inside `commit`, and the transaction stays open. ox-rusqlite rolls it back and returns the error. The same happens with a savepoint.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
let mut c = Connection::open_in_memory()?;
c.execute_batch("PRAGMA foreign_keys=1;
    CREATE TABLE t(id INTEGER PRIMARY KEY);
    CREATE TABLE k(p REFERENCES t(id) DEFERRABLE INITIALLY DEFERRED)")?;
let mut t = c.transaction()?; // and c.savepoint()
t.set_drop_behavior(DropBehavior::Panic);
t.execute("INSERT INTO k VALUES(99)", [])?;
t.commit()
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-5/repro/api-drop-behavior-panic.sh`; it runs the case `drop_behavior_panic_commit_fails` of the check's probe.

## Expected (original SQLite)

The value is the result of `commit` and whether a transaction is open afterwards, first for the transaction, then for the savepoint. `unwinds(...)` is a panic with its message.

```
drop_behavior_panic_commit_fails	unwinds(Transaction dropped unexpectedly.) open=true ; unwinds(Savepoint dropped unexpectedly.) open=true
```

## Actual (ox-sqlite)

```
drop_behavior_panic_commit_fails	err(SqliteFailure 787: FOREIGN KEY constraint failed) open=false ; err(SqliteFailure 787: FOREIGN KEY constraint failed) open=false
```

With `DropBehavior::Commit` both sides do the same (`drop_behavior_commit_commit_fails`).

## Why a user would hit this

rusqlite's documentation says of `DropBehavior::Panic`: "Used to enforce intentional behavior during development." A program that sets it to find each transaction that did not end well is not told by a panic here. After it, a program that catches the panic finds its rows still in the open transaction with rusqlite and rolled back with ox-rusqlite. ox-rusqlite's answer may be the more useful one, and it is intended: `serialize_savepoint_and_drop_panic_unwind` in `crates/ox-rusqlite/tests/level2.rs` says "Failed explicit commit under DropBehavior::Panic returns Err without panicking in Drop." and checks that no transaction is open afterwards. But "Differences from rusqlite" in docs/ox-rusqlite.md does not name it.

## Suspected area

By the code, not run: `Transaction::commit`, `Transaction::rollback` and `Savepoint::commit` in `crates/ox-rusqlite/src/lib.rs` change `DropBehavior::Panic` to `DropBehavior::Rollback` before they run the SQL. In rusqlite 0.44.0 `commit` in `src/transaction.rs` leaves it as it is, and the drop calls `finish_`. rusqlite 0.43.0 does the same as 0.44.0.

Related, but not the same:

- #147 (closed) was about the names of savepoints and `DropBehavior::Ignore`.
