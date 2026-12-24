**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 2 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared every line below with the CI results, looked for a documented limit and for an earlier issue with the same case, and checked the probe against the opposite direction, which is the same on both sides. The bug stood.

## Minimal reproduction

A connection has `b.db` attached and writes to it. Its `COMMIT` is refused, because another connection reads. The transaction stays open, and the program tries `COMMIT` again later. In SQLite the writer keeps a lock (PENDING) that lets no new reader in, so the second `COMMIT` works as soon as the old reader ends. In ox-rusqlite a new reader that has `b.db` as its main database gets in, and the second `COMMIT` is refused too. All connections have a busy timeout of 0; the database uses the default rollback journal.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// b.db has the table t with 3 rows
let w = Connection::open(":memory:")?;
w.execute_batch("ATTACH 'b.db' AS x")?;
let first = Connection::open("b.db")?;
let r = Connection::open("b.db")?;
// (busy_timeout(Duration::ZERO) on all three; w and r have read t once)
first.execute_batch("BEGIN; SELECT count(*) FROM t")?;

w.execute_batch("BEGIN; INSERT INTO t(x) VALUES('w'); COMMIT"); // SQLITE_BUSY

// pending_far_select: a new reader
r.execute_batch("BEGIN")?;
r.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)); // SQLITE_BUSY?

first.execute_batch("COMMIT")?;
w.execute_batch("COMMIT"); // Ok?
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

The other cases differ in how `r` reads:

| Case | What `r` does |
| --- | --- |
| `pending_far_cursor` | steps `SELECT id FROM t ORDER BY id` to its first row and stays there |
| `pending_far_blob` | `blob_open`, read only, and keeps the blob |
| `pending_far_fresh_prepare` | prepares a `SELECT` as its first use of the file |
| `pending_far_user_version` | `PRAGMA user_version` |
| `pending_far_serialize` | `serialize("main")` |
| `pending_far_backup_source` | one step of a backup from `b.db` |

Kept as `checks/6-variant-hunt-5/repro/reader-enters-after-refused-commit.sh`; it runs the case `pending_far_select` and the six cases above of the check's probe.

## Expected (original SQLite)

Each line is a case and its value: `refused` is the first `COMMIT`, `reader` what the new reader got, `then` the results of the `COMMIT` of `first` and of the second one of `w`. `open, again` is a third `COMMIT` of `w`, after `r` was closed.

```
pending_far_select	refused=err(DatabaseBusy,5) reader=err(DatabaseBusy,5) then=ok ok committed rows=4
pending_far_cursor	refused=err(DatabaseBusy,5) reader=err(DatabaseBusy,5) then=ok ok committed rows=4
pending_far_blob	refused=err(DatabaseBusy,5) reader=err(DatabaseBusy,5) then=ok ok committed rows=4
pending_far_fresh_prepare	refused=err(DatabaseBusy,5) reader=err(DatabaseBusy,5) then=ok ok committed rows=4
pending_far_user_version	refused=err(DatabaseBusy,5) reader=err(DatabaseBusy,5) then=ok ok committed rows=4
pending_far_serialize	refused=err(DatabaseBusy,5) reader=err(DatabaseBusy,5) then=ok ok committed rows=4
pending_far_backup_source	refused=err(DatabaseBusy,5) reader=Busy then=ok ok committed rows=4
```

## Actual (ox-sqlite)

```
pending_far_select	refused=err(DatabaseBusy,5) reader=3 then=ok err(DatabaseBusy,5) open, again ok rows=4
pending_far_cursor	refused=err(DatabaseBusy,5) reader=1 then=ok err(DatabaseBusy,5) open, again ok rows=4
pending_far_blob	refused=err(DatabaseBusy,5) reader=size 1 then=ok err(DatabaseBusy,5) open, again ok rows=4
pending_far_fresh_prepare	refused=err(DatabaseBusy,5) reader=ok then=ok ok committed rows=4
pending_far_user_version	refused=err(DatabaseBusy,5) reader=0 then=ok ok committed rows=4
pending_far_serialize	refused=err(DatabaseBusy,5) reader=8192 then=ok ok committed rows=4
pending_far_backup_source	refused=err(DatabaseBusy,5) reader=More then=ok ok committed rows=4
```

- In all seven cases the new reader gets in, where SQLite gives `SQLITE_BUSY`.
- In the first three it still reads at the second `COMMIT`, which is then refused. SQLite commits there.
- No data is lost: the third `COMMIT` works.

The other way round (the writer has `b.db` as its main database, the readers have it attached; `pending_near_...`) all seven cases are the same on both sides.

`docs/ox-rusqlite.md` says: "A file can be open in one connection and attached to another; they wait for each other's locks, as in rusqlite." Here the reader does not see the writer's lock.

## Why a user would hit this

A program collects data from several files through `ATTACH` and repeats a `COMMIT` that was refused. Other parts of the program open the same file directly and read it often. With SQLite the second or third try works. With ox-rusqlite a new reader can get in between the tries, and the next try is refused too. This concerns writers with no busy timeout or a short one: with a longer one, such as rusqlite's default of 5 seconds, `COMMIT` waits inside the call (not run here).

## Suspected area

By the code, not run: `Waiting` and `Connection::let_writers` in `crates/ox-rusqlite/src/lib.rs`, added for #133. The two connections are in different library instances. An instance that already reads the file takes no new lock for one more reader, so it does not see the PENDING lock of the other instance. The list of waiting writers makes up for that, but a writer is in it only while its call waits. When the call returns `SQLITE_BUSY` the entry is gone, while the PENDING lock is still held.

The missing entry is not the only reason:

- `let_writers` waits only as long as the reader's own busy timeout; then the query starts all the same. With the timeout of 0 used here, the `SELECT` and the cursor would get in even if the entry were still there.
- `let_writers` is called only when a statement starts, and it skips pragmas. `blob_open`, `prepare`, `serialize` and the source of a backup do not go through it, so by the code they are not held back even while the writer waits inside its call.

In SQLite `unixLock` (`src/os_unix.c`) looks at the lock state that all connections of the process share.

Related: #133 (closed) had the same cause. Its fix covers plain queries that start while the writer waits inside a call. A writer whose `COMMIT` has returned is not covered, so #133 is fixed only in part.

Part of this may be deliberate: ox-rusqlite's own test `a_writer_with_the_file_attached_has_its_turn` (`crates/ox-rusqlite/tests/waits.rs`) expects that a reader whose busy timeout has run out does read while the writer waits. The documentation does not say so.
