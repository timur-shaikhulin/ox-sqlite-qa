**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared every line below with the CI results, looked for a step in the probe that depends on order, read the wait in SQLite's and ox-rusqlite's code, and checked whether #56, #113 or #133 already cover it. The bug stood.

## Minimal reproduction

Some connections read a file so that their reads overlap. Another connection needs the file for itself: `VACUUM`, `BEGIN EXCLUSIVE`, or a backup or `restore` into the file. In SQLite it waits with a lock that keeps new readers and writers out, so it gets its turn as soon as the present readers end. ox-rusqlite gives this lock up during the wait. New readers come in, and the call fails with "database is locked" when the busy timeout ends. The database uses the default rollback journal.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// a.db has the table t with 3 rows, in rollback-journal mode
// six threads, each with its own connection, started 6 ms apart, repeat this:
let mut stmt = c.prepare("SELECT id FROM t ORDER BY id LIMIT 3")?;
let mut rows = stmt.query([])?;
while rows.next()?.is_some() { thread::sleep(Duration::from_millis(10)); }
drop(rows);
thread::sleep(Duration::from_millis(5));

// main thread: four times, with a pause of 40 ms
let w = Connection::open("a.db")?;
w.busy_timeout(Duration::from_millis(1500))?;
w.execute_batch("VACUUM")   // or "BEGIN EXCLUSIVE; COMMIT",
                            // or Backup::new(&src, &mut w)?.step(-1),
                            // or w.restore("main", "s.db", None)
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

The `keeps_` cases show the cause without threads. A reader is in a transaction, and `w` makes the call with a busy handler. When the handler is asked the first time, another connection of the file tries `SELECT count(*) FROM t` and `BEGIN IMMEDIATE`. The second time, the reader ends. For the checkpoints (`FULL`, `RESTART`, `TRUNCATE` through `wal_checkpoint_v2`, and `PRAGMA wal_checkpoint(TRUNCATE)`) the file is in WAL mode and the other connection tries an `INSERT`. With `_attached` the reader and the other connection have the file attached.

Kept as `checks/6-variant-hunt-5/repro/wait-gives-up-its-lock.sh`; it runs the 22 cases below of the check's probe.

## Expected (original SQLite)

Each line is a case and its value. `ok 4 of 4` is how many of the four calls succeeded, then their errors and those of the readers. In the `keeps_` cases the result of the call comes first, in brackets what the other connection got during the wait, and at the end the number of rows.

```
threads_beside_readers_begin_exclusive	ok 4 of 4 [] reader_errors=[]
threads_beside_readers_vacuum	ok 4 of 4 [] reader_errors=[]
threads_beside_readers_backup_into	ok 4 of 4 [] reader_errors=[]
threads_beside_readers_restore_into	ok 4 of 4 [] reader_errors=[]
keeps_begin_exclusive	ok commit=ok [reads=err(DatabaseBusy,5) begins_to_write=err(DatabaseBusy,5) reader_ends=ok] rows=3
keeps_begin_exclusive_attached	ok commit=ok [reads=err(DatabaseBusy,5) begins_to_write=err(DatabaseBusy,5) reader_ends=ok] rows=3
keeps_vacuum	ok [reads=err(DatabaseBusy,5) begins_to_write=err(DatabaseBusy,5) reader_ends=ok] rows=3
keeps_vacuum_attached	ok [reads=err(DatabaseBusy,5) begins_to_write=err(DatabaseBusy,5) reader_ends=ok] rows=3
keeps_journal_mode_wal	wal [reads=err(DatabaseBusy,5) begins_to_write=err(DatabaseBusy,5) reader_ends=ok] rows=3
keeps_journal_mode_wal_attached	wal [reads=err(DatabaseBusy,5) begins_to_write=err(DatabaseBusy,5) reader_ends=ok] rows=3
keeps_backup_into	Done [reads=err(DatabaseBusy,5) begins_to_write=err(DatabaseBusy,5) reader_ends=ok] rows=5
keeps_backup_into_attached	Done [reads=err(DatabaseBusy,5) begins_to_write=err(DatabaseBusy,5) reader_ends=ok] rows=5
keeps_restore_into	ok [reads=err(DatabaseBusy,5) begins_to_write=err(DatabaseBusy,5) reader_ends=ok] rows=5
keeps_restore_into_attached	ok [reads=err(DatabaseBusy,5) begins_to_write=err(DatabaseBusy,5) reader_ends=ok] rows=5
keeps_checkpoint_full	(1, 1) [inserts=err(DatabaseBusy,5) reader_ends=ok] rows=4
keeps_checkpoint_full_attached	(1, 1) [inserts=err(DatabaseBusy,5) reader_ends=ok] rows=4
keeps_checkpoint_restart	(1, 1) [inserts=err(DatabaseBusy,5) reader_ends=ok] rows=4
keeps_checkpoint_restart_attached	(1, 1) [inserts=err(DatabaseBusy,5) reader_ends=ok] rows=4
keeps_checkpoint_truncate	(0, 0) [inserts=err(DatabaseBusy,5) reader_ends=ok] rows=4
keeps_checkpoint_truncate_attached	(0, 0) [inserts=err(DatabaseBusy,5) reader_ends=ok] rows=4
keeps_checkpoint_pragma	(0, 0, 0) [inserts=err(DatabaseBusy,5) reader_ends=ok] rows=4
keeps_checkpoint_pragma_attached	(0, 0, 0) [inserts=err(DatabaseBusy,5) reader_ends=ok] rows=4
```

## Actual (ox-sqlite)

```
threads_beside_readers_begin_exclusive	ok 0 of 4 ["err(DatabaseBusy,5)"] reader_errors=[]
threads_beside_readers_vacuum	ok 0 of 4 ["err(DatabaseBusy,5)"] reader_errors=[]
threads_beside_readers_backup_into	ok 0 of 4 ["Busy"] reader_errors=[]
threads_beside_readers_restore_into	ok 0 of 4 ["err(DatabaseBusy,5)"] reader_errors=[]
keeps_begin_exclusive	ok commit=ok [reads=3 begins_to_write=ok reader_ends=ok] rows=3
keeps_begin_exclusive_attached	ok commit=ok [reads=3 begins_to_write=ok reader_ends=ok] rows=3
keeps_vacuum	ok [reads=3 begins_to_write=ok reader_ends=ok] rows=3
keeps_vacuum_attached	ok [reads=3 begins_to_write=ok reader_ends=ok] rows=3
keeps_journal_mode_wal	wal [reads=3 begins_to_write=ok reader_ends=ok] rows=3
keeps_journal_mode_wal_attached	wal [reads=3 begins_to_write=ok reader_ends=ok] rows=3
keeps_backup_into	Done [reads=3 begins_to_write=ok reader_ends=ok] rows=5
keeps_backup_into_attached	Done [reads=3 begins_to_write=ok reader_ends=ok] rows=5
keeps_restore_into	ok [reads=3 begins_to_write=ok reader_ends=ok] rows=5
keeps_restore_into_attached	ok [reads=3 begins_to_write=ok reader_ends=ok] rows=5
keeps_checkpoint_full	(2, 2) [inserts=ok reader_ends=ok] rows=5
keeps_checkpoint_full_attached	(2, 2) [inserts=ok reader_ends=ok] rows=5
keeps_checkpoint_restart	(2, 2) [inserts=ok reader_ends=ok] rows=5
keeps_checkpoint_restart_attached	(2, 2) [inserts=ok reader_ends=ok] rows=5
keeps_checkpoint_truncate	(0, 0) [inserts=ok reader_ends=ok] rows=5
keeps_checkpoint_truncate_attached	(0, 0) [inserts=ok reader_ends=ok] rows=5
keeps_checkpoint_pragma	(0, 0, 0) [inserts=ok reader_ends=ok] rows=5
keeps_checkpoint_pragma_attached	(0, 0, 0) [inserts=ok reader_ends=ok] rows=5
```

- None of the four calls succeeds beside the readers, where SQLite does all four. The busy timeout was 1.5 seconds; rusqlite's default of 5 seconds was not run.
- During the wait another connection can read and even begin a write, where SQLite refuses both.
- During a checkpoint's wait another connection can add to the log, where SQLite refuses it. SQLite's documentation of `SQLITE_CHECKPOINT_FULL` says: "This mode blocks new database writers while it is pending".

A plain `INSERT` beside the same readers (`threads_beside_readers_insert`) gives the same result on both sides. So do `TRUNCATE` checkpoints beside the readers and a busy writer (`threads_checkpoints`).

For `PRAGMA journal_mode=WAL` and for the checkpoints CI shows only that the lock is given up, not a failure: `journal_mode=WAL` was not run beside the overlapping readers.

`docs/ox-rusqlite.md` says that a call that waits for a lock is made again after each wait, and: "Its result is the same". Here it is not.

## Why a user would hit this

A server has a pool of connections that read all the time. A nightly `VACUUM`, or a backup restored into the live file, gets its turn with rusqlite as soon as the present readers end. With ox-rusqlite it can fail each time, as long as the reads overlap.

## Suspected area

By the code, not run: `Connection::record_busy` and `Connection::retrying_from` in `crates/ox-rusqlite/src/lib.rs`. For these calls the library's busy handler does not wait: it answers no, the call ends with `SQLITE_BUSY`, and after a pause the whole call is made again. In SQLite the wait is inside the call, with the lock kept:

- `sqlite3PagerBegin` (`src/pager.c`) takes the RESERVED lock and then waits in `pager_wait_on_lock` for the EXCLUSIVE one; meanwhile the PENDING lock keeps new readers out. When the call ends with BUSY, `unlockBtreeIfUnused` (`src/btree.c`) gives all of it up.
- `sqlite3WalCheckpoint` (`src/wal.c`) keeps the log's writer lock while it waits for readers.
- For a backup the wait is in `Backup::copy`, also outside the library.

`Connection::retrying_from` registers a waiting writer (`Waiting`) only if it still has the PENDING lock after the refused call. These calls have no lock left then.

Related: #56 (closed) was the same starvation for a plain write, and #133 (closed) for a writer that has the file attached. Both are fixed for writes whose transaction is already open. The calls here were not covered. A comment in #56 says: "Left: `VACUUM` and a change of `journal_mode` are still run again while they wait." It does not mention that new readers can keep the call out until it fails.
