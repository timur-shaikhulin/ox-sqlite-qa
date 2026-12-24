**Bug hunter:** OxSmith

**Likelihood:** Feature 2 × Data 1 × Defaults 2 = 4 (`likelihood:low`).
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer looked for a documented reason, for an accident of the original and for a wrong test. SQLite's source turns the counting of a statement off when it finds the schema changed, to keep `sqlite3_changes()` as it was. The total stays wrong for the rest of the connection's life.

## Minimal reproduction

The same program runs over rusqlite 0.44.0 with the original SQLite and over ox-rusqlite. Rollback journal, the default.

```rust
let a = Connection::open("a.db")?;
a.execute_batch("CREATE TABLE kept(x); CREATE TABLE gone(x)")?;
let b = Connection::open("a.db")?;
let r = Connection::open("a.db")?;
b.execute("INSERT INTO kept VALUES (1),(2),(3),(4),(5)", [])?;
b.execute("INSERT INTO kept VALUES (6),(7),(8)", [])?;   // changes() is 3, total_changes() is 8
a.execute_batch("DROP TABLE gone")?;
r.execute_batch("BEGIN; SELECT * FROM kept")?;           // another connection reads the file
b.execute("INSERT INTO gone VALUES (1)", []);            // fails: no such table
// b.changes(), b.total_changes()
```

This is a short form of the case `counts_after_dropped_table_beside_reader` and was not run by itself. The write must be outside a transaction, and `b` must not have read the file since the schema changed. In place of the reader, two other things give the same: a handler set with `busy_handler` on `b`, or the changed file being attached to `b` while it is the main database of `a`.

Kept as `checks/6-fuzz-and-speed/repro/counts-after-a-refused-write.sh` in ox-sqlite-qa.

## Expected (original SQLite)

`changes()` and `total_changes()` before and after the write that fails:

```
counts_after_dropped_table_beside_reader	(3, 8) then (3, 8) (no such table: gone)
counts_after_dropped_table_with_busy_handler	(3, 8) then (3, 8) (no such table: gone)
counts_after_dropped_table_attached	(3, 8) then (3, 8) (no such table: gone)
counts_after_dropped_column_beside_reader	(3, 8) then (3, 8) (table gone has no column named y)
```

## Actual (ox-sqlite)

```
counts_after_dropped_table_beside_reader	(3, 8) then (0, 5) (no such table: gone)
counts_after_dropped_table_with_busy_handler	(3, 8) then (0, 5) (no such table: gone)
counts_after_dropped_table_attached	(3, 8) then (0, 5) (no such table: gone)
counts_after_dropped_column_beside_reader	(3, 8) then (0, 5) (table gone has no column named y)
```

The other three cases are the variants named above, and a write to a column that is not there. #188 is another way to wrong counts, by a deferred foreign key.

The rows of the `INSERT` before the failed write are taken from the counts, though they are in the table. Without a reader, a handler or the attached file both engines give `(3, 8)` twice (case `counts_after_dropped_table`, SAME). A write refused with "database is locked" gives the same counts on both, too (the `counts_after_locked_by_*` cases, SAME). The reviewer saw no difference in WAL mode, nor inside `BEGIN`; that was not run in CI.

## Why a user would hit this

A program that keeps its connections open while another connection migrates the schema, and that uses `total_changes()` to see whether anything was written: after the failed write the total is lower than before it, so the difference of two totals is too small.

## Suspected area

ox-rusqlite's own transaction around a write that may have to wait: what it takes back after a failure. By the code, not run separately.
