**Likelihood:** Feature 2 × Data 3 × Defaults 2 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `777673838b67f50f1b4526739cd6e19484f79033`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (ran the original on the `unix-excl` VFS that ox-sqlite uses as a control: it reads the database with `mode=ro`; also checked the harness code, existing issues and the documented limits: a test of the crate expects 5386 for an unwritable file, but no user document says so)

## Minimal reproduction

```rust
use rusqlite::Connection; // for ox-sqlite: rusqlite = { package = "ox-rusqlite", ... }

fn main() -> rusqlite::Result<()> {
    // a.db must not exist yet
    {
        let c = Connection::open("a.db")?;
        c.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0))?;
        c.execute_batch("CREATE TABLE t(a INTEGER); INSERT INTO t VALUES (1), (2);")?;
    }
    // The same happens with chmod 444 on a.db followed by Connection::open("a.db").
    let c = Connection::open("file:a.db?mode=ro")?;
    let n: i64 = c.query_row("SELECT count(*) FROM t", [], |r| r.get(0))?;
    println!("{n}");
    Ok(())
}
```

The same in SQL, with a read-only `ATTACH` (`os_wal_attach_readonly.sql`):

```sql
ATTACH 'os_ro.db' AS w;
PRAGMA w.journal_mode=WAL;
CREATE TABLE w.t(x);
INSERT INTO w.t VALUES(1),(2);
DETACH w;
ATTACH 'file:os_ro.db?mode=ro' AS r;
SELECT count(*), sum(x) FROM r.t;
```

The same error also appears with a read-write open on the `unix` VFS (`os_wal_vfs_unix.sql`):

```sql
ATTACH 'file:os_unix.db?vfs=unix' AS u;
PRAGMA u.journal_mode=WAL;
CREATE TABLE u.t(x);
INSERT INTO u.t VALUES(1),(2);
SELECT count(*), sum(x) FROM u.t;
```

CI reruns it from `checks/6-variant-hunt/repro/wal-without-write-access.sh`.

## Expected (original SQLite)

```
shell_wal_readonly_flag                 rc=0 2|3
shell_wal_uri_mode_ro                   rc=0 2|3
shell_wal_mode_444                      rc=0 2|3
control_original_on_unix_excl           rc=0 2|3
ro_wal_uri_mode_ro                      2
wal_database_without_write_permission   2
```

In `control_original_on_unix_excl` the original opens `file:x.db?mode=ro&vfs=unix-excl` (this row is from CI run 50992949530).

`os_wal_attach_readonly.sql` and `os_wal_vfs_unix.sql`, output of each (exit code 0):

```
wal
2|3
```

## Actual (ox-sqlite)

```
shell_wal_readonly_flag                 rc=1 Parse error near line 1: disk I/O error (5386)
shell_wal_uri_mode_ro                   rc=1 Parse error near line 1: disk I/O error (5386)
shell_wal_mode_444                      rc=1 Parse error near line 1: disk I/O error (5386)
control_original_on_unix_excl           rc=1 Parse error near line 1: disk I/O error (5386)
ro_wal_uri_mode_ro                      err(SystemIoFailure,5386)
wal_database_without_write_permission   err(SystemIoFailure,5386)
```

`os_wal_attach_readonly.sql` (exit code 1), stdout then stderr:

```
wal
```

```
Runtime error near line 6: disk I/O error (5386)
Parse error near line 7: no such table: r.t (1)
```

`os_wal_vfs_unix.sql` (exit code 1), stdout then stderr:

```
wal
```

```
Runtime error near line 3: disk I/O error (5386)
Parse error near line 4: no such table: u.t (1)
Parse error near line 5: no such table: u.t (1)
```

`ro_wal_open_flag` (`Connection::open_with_flags` with `SQLITE_OPEN_READ_ONLY` on a writable file) is the same on both: `2`.

## Why a user would hit this

A program that uses WAL opens the database read-only (a `mode=ro` URI, a read-only `ATTACH`, `sqlite3 -readonly`) for a report or an inspection, or gets a file it has no permission to write, and cannot read any of its data. The README's "Today's limits" and "Differences from rusqlite" in `docs/ox-rusqlite.md` do not say so; the latter says "WAL works inside the process".

## Suspected area

By the code, not run: the runtime's `mmap64` refuses `MAP_SHARED` (`crates/ox-sqlite/src/crt/posix.rs`), and `src/os_unix.c` (`unixShmMap`) needs such a mapping of the `-shm` file for a file opened read-only and on the `unix` VFS. `ox-rusqlite` avoids it for the `SQLITE_OPEN_READ_ONLY` flag on a writable file by opening read-write with query-only on. A test of the crate (`crates/ox-rusqlite/tests/level2.rs`) asserts 5386 for an unwritable WAL file. Related but different symptom: #17 (`PRAGMA mmap_size`, also the refused shared mapping).
