**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Nondeterminism: each case ran twice on each engine, none was unstable. Quotes: all 11 pairs match the CI output. Version and VFS: the original opens the file with the VFS `unix` by name, ox-sqlite with its default; both wait for the same lock and end with the same result code. Probe: the counters start after the setup, the reader's transaction is open before the write. Documentation: no text describes a second run of a write. Duplicates: #56 and #97 are the same effect inside one library instance, #113, #116 and #117 have other causes.

## Minimal reproduction

One connection has `a.db` as its main database and inserts. Another connection has the same file attached and reads it in a transaction, so the insert has to wait at its commit. SQLite runs the `INSERT` once and waits. ox-rusqlite rolls it back and runs it a second time, with its user functions, triggers and hooks. If the reader ends in time, the values of the second run are stored. The database uses the default rollback journal.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// f() returns the number of its call: 1, 2, 3 ...
let w = Connection::open("a.db")?; // t(id INTEGER PRIMARY KEY, x) with 3 rows
let r = Connection::open(":memory:")?;
r.execute_batch("ATTACH 'a.db' AS x")?;
r.execute_batch("BEGIN; SELECT count(*) FROM t")?;

// once_insert_waits: a thread runs COMMIT on r after 300 ms
w.busy_timeout(Duration::from_secs(10))?;
w.execute("INSERT INTO t(x) VALUES(f())", [])?;
// SELECT x FROM t ORDER BY id DESC LIMIT 1: 1?

// once_insert_refused: instead, r stays in its transaction
w.busy_timeout(Duration::from_millis(200))?;
w.execute("INSERT INTO t(x) VALUES(f())", []); // SQLITE_BUSY; f called once?
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

The other cases are `once_insert_refused` with one thing changed:

| Case | What is different |
| --- | --- |
| `once_update_refused` | `UPDATE t SET x=f()` on the three rows |
| `once_trigger_refused` | a plain `INSERT`; a trigger calls `f()` and writes to a second table |
| `once_batch_refused` | the `INSERT` through `execute_batch` |
| `once_cached_statement_refused` | the `INSERT` through `prepare_cached` |
| `once_attached_writer_refused` | the writer has the file attached, the reader has it as its main database |
| `once_two_attached_refused` | both have it attached |
| `once_second_file_refused` | the writer has attached a second file and writes to that one; the reader has it attached too |
| `once_hard_link_refused` | the reader opens the file through a hard link |
| `once_exclusive_mode_refused` | the reader has `PRAGMA x.locking_mode=EXCLUSIVE` and no transaction |

Kept as `checks/6-variant-hunt-4/repro/write-runs-twice-reader-other-instance.sh`; it runs the case `once_insert_waits` and the ten cases above of the check's probe.

## Expected (original SQLite)

Each line is a case and its value: the result of the write, then how often `f()`, the update hook, the commit hook and the rollback hook were called. `stored` is the value in the new row, `rows` the number of rows afterwards (3 before).

```
once_insert_refused	err(DatabaseBusy,5) calls=1 updates=1 commits=0 rollbacks=1 rows=3 reader=3
once_insert_waits	1 calls=1 updates=1 commits=1 rollbacks=0 stored=1 reader=4
once_update_refused	err(DatabaseBusy,5) calls=3 updates=3 commits=0 rollbacks=1 rows=3 first=a
once_trigger_refused	err(DatabaseBusy,5) calls=1 updates=2 commits=0 rollbacks=1 rows=3 log=0
once_batch_refused	err(DatabaseBusy,5) calls=1 updates=1 commits=0 rollbacks=1 rows=3
once_cached_statement_refused	err(DatabaseBusy,5) calls=1 updates=1 commits=0 rollbacks=1 rows=3
once_attached_writer_refused	err(DatabaseBusy,5) calls=1 updates=1 commits=0 rollbacks=1 rows=3
once_two_attached_refused	err(DatabaseBusy,5) calls=1 updates=1 commits=0 rollbacks=1 rows=3
once_hard_link_refused	err(DatabaseBusy,5) calls=1 updates=1 commits=0 rollbacks=1 rows=3
once_exclusive_mode_refused	err(DatabaseBusy,5) calls=1 updates=1 commits=0 rollbacks=1 rows=3
once_second_file_refused	err(DatabaseBusy,5) calls=1 updates=1 commits=0 rollbacks=1 rows=3
```

## Actual (ox-sqlite)

```
once_insert_refused	err(DatabaseBusy,5) calls=2 updates=2 commits=0 rollbacks=2 rows=3 reader=3
once_insert_waits	1 calls=2 updates=2 commits=1 rollbacks=1 stored=2 reader=4
once_update_refused	err(DatabaseBusy,5) calls=6 updates=6 commits=0 rollbacks=2 rows=3 first=a
once_trigger_refused	err(DatabaseBusy,5) calls=2 updates=4 commits=0 rollbacks=2 rows=3 log=0
once_batch_refused	err(DatabaseBusy,5) calls=2 updates=2 commits=0 rollbacks=2 rows=3
once_cached_statement_refused	err(DatabaseBusy,5) calls=2 updates=2 commits=0 rollbacks=2 rows=3
once_attached_writer_refused	err(DatabaseBusy,5) calls=2 updates=2 commits=0 rollbacks=2 rows=3
once_two_attached_refused	err(DatabaseBusy,5) calls=2 updates=2 commits=0 rollbacks=2 rows=3
once_hard_link_refused	err(DatabaseBusy,5) calls=2 updates=2 commits=0 rollbacks=2 rows=3
once_exclusive_mode_refused	err(DatabaseBusy,5) calls=2 updates=2 commits=0 rollbacks=2 rows=3
once_second_file_refused	err(DatabaseBusy,5) calls=2 updates=2 commits=0 rollbacks=2 rows=3
```

- `once_insert_waits`: the `INSERT` succeeds on both sides, but the stored value is 2 instead of 1. The rollback hook was called although nothing failed for the caller.
- In the ten other cases both sides give the same error and leave the same rows. `f()`, the update hook and the rollback hook were called twice as often.

When it happens, by the cases (CI prints only the cases that differ; the first four rows are among its 75 `SAME`):

| Situation | ox-sqlite |
| --- | --- |
| both connections have opened the file by the same path (`control_once_same_instance`) | same output as SQLite |
| the file is in WAL mode (`control_once_wal_reader`) | same output as SQLite |
| `INSERT ... RETURNING` through `query_row` (`once_returning_refused`) | same output as SQLite |
| the write is inside `BEGIN` ... `COMMIT` or a savepoint (`once_explicit_commit`, `once_savepoint_release`) | same output as SQLite |
| a single write outside a transaction, rollback journal, the file attached on one side or both, or a hard link on one side | runs twice |

CI shows a wrong stored value only with a user function. Statements that use `last_insert_rowid()` or `changes()` were not tested. All cases set a busy timeout. A program that sets none has rusqlite's default of 5 seconds, so by the code it is affected too; with a timeout of 0 there should be no second run. No case tests either.

## Why a user would hit this

A program has one connection on a database, and another one that attaches the same file, for a query over two databases or a copy. While that one reads, the first inserts with a function that makes the next number, or has an update hook that writes a log or tells a cache what changed. A number is skipped, and the log has the change twice.

## Suspected area

By the code, not run: `Connection::commit_may_wait` in `crates/ox-rusqlite/src/lib.rs`. `Statement::step_write` runs a write in a transaction of its own when its commit may have to wait, so that only the `COMMIT` is tried again. On the first try `commit_may_wait` looks for a reader only among the connections of the same library instance (`self.lib.dbs()`). The instance is chosen by the path of the main database, so a connection that has the file attached, or open by another name, is in another instance and is not seen. (A writer that is alone in its instance is not even asked about: `alone` in `step_write`.)

The write then runs without that transaction. Its commit gets `SQLITE_BUSY`, and `sqlite3VdbeHalt` (`src/vdbeaux.c`) rolls it back. The next try has `waited` set, uses the transaction, and so runs the write a second and last time. A comment there expects this: "this write has waited already, maybe for one not known here".

- With `RETURNING` the wait is in `Statement::go_on`, which asks `end_may_wait`. That looks at the connection's own lock, not at who reads.
- In an explicit transaction the `COMMIT` is a statement of its own, and only it is tried again.

Related, but not the same:

- #56 (closed) was the same effect with a reader of the same instance. #97 (closed) was the same with a lock held through `locking_mode=EXCLUSIVE`. Both fixes look only inside one instance; `control_once_same_instance` shows that #56 itself is not back.
- #28 (closed) is what made these cases possible with the default VFS: since 0.2.16 a file can be open in one connection and attached to another.
- #113 is about callbacks that are called again for each try while the write itself runs once. Here the whole write is rolled back and run again, once.
- #116 is a write that is lost because nothing waits. #117 depends on the text of the statement.
