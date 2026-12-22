**Likelihood:** Feature 2 × Data 3 × Defaults 2 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `777673838b67f50f1b4526739cd6e19484f79033`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (looked for a documented limit or intended difference in README, docs/ox-rusqlite.md and rustdoc, a harness mistake in both probes, and an existing issue; only a source comment describes the emulation, and it says the connection is "kept from writing", so writing is not the intent)

## Minimal reproduction

```rust
use rusqlite::backup::Backup; // `rusqlite` is ox-rusqlite under that name
use rusqlite::{Connection, OpenFlags, Result};

fn small_db(p: &str) -> Result<()> {
    Connection::open(p)?.execute_batch(
        "CREATE TABLE t(a INTEGER, b BLOB); INSERT INTO t VALUES (1, x'0102'), (2, x'0304');")
}

fn read_only(p: &str) -> Result<Connection> {
    Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

fn main() -> Result<()> {
    // run in an empty directory
    // 1. journal_mode=WAL converts the file
    small_db("a.db")?;
    let c = read_only("a.db")?;
    println!("{:?}", c.query_row("PRAGMA journal_mode = WAL", [], |r| r.get::<_, String>(0)));
    drop(c);
    println!("header_write_version={}", std::fs::read("a.db").unwrap()[18]);

    // 2. a backup INTO the read-only connection replaces the database
    small_db("b.db")?;
    let src = Connection::open_in_memory()?;
    src.execute_batch("CREATE TABLE other(y)")?;
    let mut ro = read_only("b.db")?;
    println!("{:?}", Backup::new(&src, &mut ro).and_then(|b| b.step(-1)));
    drop(ro);
    let names: String = Connection::open("b.db")?
        .query_row("SELECT group_concat(name) FROM sqlite_schema", [], |r| r.get(0))?;
    println!("tables_after={names}");

    // 3. what a read-only connection may do in SQLite is refused
    small_db("c.db")?;
    let c = read_only("c.db")?;
    println!("{:?}", c.query_row("PRAGMA query_only", [], |r| r.get::<_, i64>(0)));
    println!("{:?}", c.execute_batch("CREATE TEMP TABLE tt(x); INSERT INTO tt SELECT a FROM t;"));
    println!("{:?}", c.execute("VACUUM INTO 'copy.db'", []));
    println!("{:?}", c.execute_batch("BEGIN IMMEDIATE"));

    // 4. a hot journal is rolled back, which writes the file
    std::fs::create_dir("live").unwrap();
    std::fs::create_dir("crashed").unwrap();
    let w = Connection::open("live/h.db")?;
    w.execute_batch(
        "PRAGMA page_size = 1024; CREATE TABLE t(b);
         WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 500)
         INSERT INTO t SELECT CAST(printf('%0500d', n) AS BLOB) FROM c;
         PRAGMA cache_size = 10; BEGIN; UPDATE t SET b = zeroblob(500);")?;
    std::fs::copy("live/h.db", "crashed/h.db").unwrap();
    std::fs::copy("live/h.db-journal", "crashed/h.db-journal").unwrap();
    drop(w);
    let r = read_only("crashed/h.db").and_then(|c| {
        c.query_row("SELECT count(*) FROM t WHERE b = zeroblob(500)", [], |r| r.get::<_, i64>(0))
    });
    println!("{r:?} journal_left={}", std::path::Path::new("crashed/h.db-journal").exists());
    Ok(())
}
```

CI reruns it from `checks/6-variant-hunt/repro/readonly-connection-can-write.sh`.

## Expected (original SQLite)

Value of the original in each CI row (case, value):

```
ro_journal_mode_wal                 err(ReadOnly,8) header_write_version=1
ro_backup_into_read_only            err(ReadOnly,8) tables_after=t
ro_hot_journal                      zeroed_rows=err(ReadOnly,776) journal_left=true
ro_query_only_value                 0
ro_create_temp_table                ok rows=2
ro_vacuum_into                      ok copy_rows=2
read_only.query_only_readback       0
read_only.temp_table                
read_only.temp_rows                 1
read_only.begin_immediate           
read_only.journal_mode_wal          err 8
read_only.file_header_byte18        1
```

(An empty value is a statement that succeeded and returned no row.)

## Actual (ox-sqlite)

```
ro_journal_mode_wal                 wal header_write_version=2
ro_backup_into_read_only            Done tables_after=other
ro_hot_journal                      zeroed_rows=0 journal_left=false
ro_query_only_value                 1
ro_create_temp_table                err(ReadOnly,8) rows=err(Unknown,1)
ro_vacuum_into                      err(ReadOnly,8) copy_rows=-
read_only.query_only_readback       1
read_only.temp_table                err 8
read_only.temp_rows                 0
read_only.begin_immediate           err 8
read_only.journal_mode_wal          wal
read_only.file_header_byte18        2
```

## Why a user would hit this

Programs open a database with `SQLITE_OPEN_READ_ONLY` to be sure they cannot change it (viewers, reporting, inspection of a file left by a crash). In ox-rusqlite such a connection can replace the whole database, change its journal mode and roll back a journal, while temp tables and `VACUUM INTO`, which read-only connections are used for, fail.

## Suspected area

By the code, not run: `Connection::open_c_only` in `crates/ox-rusqlite/src/lib.rs` opens a file asked for read-only as read-write (when the file is writable), then sets `PRAGMA query_only=1` and an authorizer that keeps it on. `query_only` is not the same as a read-only file.
