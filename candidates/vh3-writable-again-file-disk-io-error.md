**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 2 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: VFS difference (unix against unix-excl), descriptor-sharing code in posix.rs, controls, duplicates #28, #31, #32, #59, #65.

## Minimal reproduction

A process opens a database file that it may not write (mode 0444) and keeps that connection open. Then the file is made writable. A second connection of the same process cannot use the file, not even to read it.

`rusqlite` is rusqlite 0.44 for the expected output and `ox-rusqlite` (under the same name) for the actual one. Run it in an empty directory on Linux, not as root (root may write the file anyway).

```rust
use rusqlite::{Connection, Result};
use std::{fs, os::unix::fs::PermissionsExt};

fn chmod(path: &str, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn count(c: &Connection, table: &str) -> Result<i64> {
    c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
}

fn main() -> Result<()> {
    Connection::open("a.db")?
        .execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1), (2);")?;

    // 1. two connections
    chmod("a.db", 0o444);
    let a = Connection::open("a.db")?;
    println!("a={:?}", count(&a, "t"));
    chmod("a.db", 0o644);
    let b = Connection::open("a.db")?;
    println!("b_read={:?}", count(&b, "t"));
    println!("b_insert={:?}", b.execute("INSERT INTO t VALUES (9)", []));
    println!("a={:?}", count(&a, "t"));
    drop((a, b));

    // 2. two ATTACH in one connection
    chmod("a.db", 0o444);
    let c = Connection::open("b.db")?;
    c.execute("ATTACH 'a.db' AS x", [])?;
    println!("x={:?}", count(&c, "x.t"));
    chmod("a.db", 0o644);
    println!("attach_y={:?}", c.execute("ATTACH 'a.db' AS y", []));
    println!("y_read={:?}", count(&c, "y.t"));
    println!("y_insert={:?}", c.execute_batch("INSERT INTO y.t VALUES (3)"));
    Ok(())
}
```

Kept as `checks/6-variant-hunt-3/repro/writable-again-file-disk-io-error.sh`; it runs the cases `writable_after_first_open` (part 1) and `writable_after_first_open_attach` (part 2) of the check's probe.

## Expected (original SQLite)

The value of the original in each CI row (case, value):

```
writable_after_first_open	a=2 b_read=2 b_insert=ok1 a=3
writable_after_first_open_attach	x=2 y_read=2 y_insert=ok
```

## Actual (ox-sqlite)

```
writable_after_first_open	a=2 b_read=err(SystemIoFailure,3850) b_insert=err(SystemIoFailure,3850) a=2
writable_after_first_open_attach	exit=3 setup err(SystemIoFailure,3850)
```

3850 is `SQLITE_IOERR_LOCK`. In the second case the probe ends at the first step that fails and does not name it. By the code it is the second `ATTACH`, because reading the file while it is read-only works in the first case.

These control cases are the same on both sides:

- `control_writable_after_first_closed`: the first connection is closed before the second one is opened. Reading and inserting work.
- `read_only_after_first_open`: the other way round, first writable, then read-only.
- `writable_after_first_open_wal`: the same steps with a WAL database.

## Why a user would hit this

A long-running program opens a database that it may only read, for example a file restored from a backup or put there by a deployment. Somebody corrects the permissions, and the program opens the file again. In SQLite the new connection reads and writes. Here each new connection gets "disk I/O error", which looks like a broken disk, until all older connections to the file are closed. No data is lost.

## Suspected area

By the code, not run: `opened` in `crates/ox-sqlite/src/crt/posix.rs`. An instance keeps one extra handle for each file, and all locks of the file are taken through it. The handle is made when the file is first opened. If the file cannot be opened for writing then, it is a copy of the read-only descriptor. A later descriptor of the same file that may write only raises the count (`e.1 += 1`), and the handle stays read-only. The `unix-excl` VFS then asks for a write lock (`unixFileLock` in `src/os_unix.c`). Linux refuses a write lock through a read-only handle, and SQLite turns that into `SQLITE_IOERR_LOCK`. In the original the write lock goes through the new connection's own descriptor.

Related, but not the same: #65 had the same error number the other way round (SQLite gave 3850 and ox-sqlite did not). #32 and #59 were about what read-only connections may do and about their locks; their cases do not come back here.
