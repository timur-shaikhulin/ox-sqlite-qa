**Likelihood:** Feature 2 × Data 3 × Defaults 2 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `3678198d6f95468d56f765f6e82b975b8bd65e99`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: looked for a documented limit (the docs promise that another process is refused; here it is let in), an effect of the `unix-excl` VFS (the same rule is in SQLite's C code, but rusqlite's default is `unix`), a probe mistake (three control cases are the same), nondeterminism (both runs agree), and a duplicate (#28, #31, #32); checked the cause against `unixFileLock` and the lock code of the runtime
**Bug hunter:** OxHunter

## Minimal reproduction

A process reads its database once through a `file:...?mode=ro` URI (a second connection, or an `ATTACH`). After that, its lock on the file is gone. Another process can write in the middle of its write transaction.

`rusqlite` is rusqlite 0.44 for the expected output and `ox-rusqlite` (under the same name) for the actual one. Run it with `cargo run --release` in an empty directory. The program starts itself again as the other process.

```rust
use rusqlite::{Connection, Result};
use std::{process::Command, time::Duration};

fn case(db: &str, attach: bool) -> Result<()> {
    let a = Connection::open(db)?;
    a.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);")?;

    // read the same file once through a read-only URI
    let mut other = None;
    if attach {
        a.execute_batch(&format!(
            "ATTACH 'file:{db}?mode=ro' AS r; SELECT count(*) FROM r.t; DETACH r"
        ))?;
    } else {
        let c = Connection::open(format!("file:{db}?mode=ro"))?;
        c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))?;
        other = Some(c);
    }

    // another process writes while `a` is in a write transaction
    a.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (100)")?;
    let out = Command::new(std::env::current_exe().unwrap()).args(["child", db]).output().unwrap();
    println!("other_process_insert={}", String::from_utf8_lossy(&out.stdout).trim());
    println!("commit={:?}", a.execute_batch("COMMIT"));
    drop((a, other));

    let rows: String = Connection::open(db)?.query_row(
        "SELECT group_concat(x) FROM (SELECT x FROM t ORDER BY x)", [], |r| r.get(0))?;
    println!("rows={rows:?}");
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 {
        // the other process
        let c = Connection::open(&args[2])?;
        c.busy_timeout(Duration::from_millis(300))?;
        println!("{:?}", c.execute("INSERT INTO t VALUES (200)", []));
        return Ok(());
    }
    case("connection.db", false)?;
    case("attach.db", true)
}
```

Kept as `checks/6-variant-hunt-2/repro/read-only-uri-drops-file-lock.sh`.

## Expected (original SQLite)

The value of the original in each CI row (case, value). The first row is `connection.db`, the second is `attach.db`:

```
second_process_write_after_uri_ro_read	other_process_insert=err(DatabaseBusy,5) commit=() rows="1,100"
second_process_write_after_attach_uri_ro_read	attach=() other_process_insert=err(DatabaseBusy,5) commit=() rows="1,100"
```

## Actual (ox-sqlite)

```
second_process_write_after_uri_ro_read	other_process_insert=1 commit=err(SystemIoFailure,5898) rows="1,100"
second_process_write_after_attach_uri_ro_read	attach=() other_process_insert=1 commit=err(SystemIoFailure,5898) rows="1,100"
```

The other process is told that its row 200 was inserted, and the row is lost. The first process is told that its commit failed with a disk I/O error, and its row 100 is in the table.

The control cases are the same on both sides (the other process gets `SQLITE_BUSY`): with no second connection, with a `mode=ro` connection that is opened but reads nothing, and with a second connection opened with the flag `SQLITE_OPEN_READ_ONLY`.

## Why a user would hit this

A program uses a `mode=ro` connection for its reports or its read pool, next to a connection that writes. Then a second copy of the program, or a cron job, writes to the same file. `docs/ox-rusqlite.md` says that "while a connection has a file open, another process (the `sqlite3` tool included) is refused it", so the user expects an error at worst. Here both processes write at the same time, and a row that was reported as inserted is lost.

## Suspected area

By the code, not run: ox-sqlite uses the `unix-excl` VFS by default. `unixFileLock` in `src/os_unix.c` takes one lock for the whole process there, once (`bProcessLock`), and later lock calls do nothing. A file that is opened read-only does not follow this rule: it locks and unlocks the file itself. When its read ends and no other connection of the process is reading, its unlock also removes the lock of the process, and `bProcessLock` still says that the lock is held, so it is not taken again while the process keeps the file open.

`Connection::open_c_only` in `crates/ox-rusqlite/src/lib.rs` knows this: its comment says that a read-only connection would "release the instance's hold on it", so a connection with the flag `SQLITE_OPEN_READ_ONLY` is opened read-write with query-only on. `mode=ro` in a URI and in `ATTACH` does not go through that. The same rule is in SQLite's own C code for `unix-excl`, but there that VFS is not the default: the original above uses `unix`, the default of rusqlite's bundled build.

Related, but not the same: #31 (a WAL database cannot be read with `mode=ro`) and #32 (what a connection with the flag `SQLITE_OPEN_READ_ONLY` may do).
