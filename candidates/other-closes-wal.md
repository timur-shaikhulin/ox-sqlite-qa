**Bug hunter:** OxSmith
**Likelihood:** Feature 2 × Data 2 × Defaults 1 = 4, raised to `likelihood:medium` (committed rows are lost)
**SQLite version:** `3.55.0` (`2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`)
**ox-sqlite commit:** `f992d992f45ad88ad922a98b1cd074d8eee54e06`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: reproduced with programs of its own. It found the conditions: this program must have tried to read while the other one had the file open; with no VFS named, with the feature `byte_range_locks`, or when the connection is closed in the normal way nothing is lost.

On Linux, a program that opens a WAL database with `vfs=unix` while a program with SQLite's own library has it open loses every row it commits after the other program has closed the file: each commit returns `Ok`, and the rows are gone when the process ends without closing its connection.

## Minimal reproduction

1. SQLite's shell opens a database in WAL mode, reads and stays open.
2. A program with `ox-rusqlite` opens the same file and tries to read. The read gets "database is locked", or waits, by the busy timeout, until the shell is gone.
3. The shell quits. It is the last one that has the file as far as it can see, so it copies the log into the database and deletes `app.db-wal` and `app.db-shm`.
4. The program commits three rows, then ends with `std::process::exit(0)`.

```rust
use rusqlite::{Connection, OpenFlags};
let c = Connection::open_with_flags_and_vfs("app.db", OpenFlags::default(), "unix")?;
c.busy_timeout(std::time::Duration::ZERO)?;
let _ = c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)); // while the shell has the file open
// now the shell quits
for i in 1000..1003 {
    assert_eq!(c.execute("INSERT INTO t VALUES (?1, 'new', NULL)", [i])?, 1);
}
std::process::exit(0);
```

With rusqlite's own busy timeout of 5 seconds there is no error at all: the read waits for the shell, succeeds, and the rows are lost all the same (second case below).

Kept as `checks/6-file-locking/repro/other-closes-wal.sh`

## Expected (original SQLite)

```
NOTE other-closes-wal orig first read: 500
three inserts: 1, 1, 1; this program has rows: 503
app.db-wal is there: true
exit without an error: true
then the file has rows: 503, of the new ones 3
integrity_check: ok
```

The same when the first read waits.

## Actual (ox-sqlite)

```
NOTE other-closes-wal ox first read: error: database is locked
three inserts: 1, 1, 1; this program has rows: 503
app.db-wal is there: false
exit without an error: true
then the file has rows: 500, of the new ones 0
integrity_check: ok
```

The case in which the first read waits:

```
NOTE other-closes-wal-while-waiting ox first read: 500
three inserts: 1, 1, 1; this program has rows: 503
app.db-wal is there: false
exit without an error: true
then the file has rows: 500, of the new ones 0
integrity_check: ok
```

## Why a user would hit this

`vfs=unix` is what the documentation names for a file that several processes use, and WAL is the usual mode of a server's database. A service is started while somebody looks into its database with the `sqlite3` shell or a viewer, who closes it later. The service goes on for days, and every row it says it has committed is in a deleted file. A service often ends without closing its connection: by a signal, by `process::exit`, or because the connection is in a `static`. The documentation says that another program's file is refused with "database is locked"; it does not say that later commits can be lost.

## Suspected area

The lock that a connection in WAL mode keeps on the database after a refused or a waiting read: SQLite's own library does not see it, so it takes the file for unused when it closes.
