**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: The documented '<3x slower' limit (this is about 260x and 34000x), the memory limit of #39/#41, the probe's time measure, and the code. detach copies the memory in use and rejoin copies it back; copied() panics when there is no room and collation_needed swallows the panic. The 300 MB controls are SAME.

## Minimal reproduction

A callback set with `Connection::collation_needed` is called when a statement names a collation that nobody has added. In rusqlite this call costs about 2 microseconds. In ox-rusqlite it costs at least 0.6 ms, and the cost grows with the data in memory. The times are of a whole `prepare` that calls the callback. Under a memory limit the collation it adds can be missing afterwards.

`rusqlite` is rusqlite 0.44 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
use rusqlite::{Connection, Result};
use std::time::Instant;

fn registers_nothing(_: &Connection, _: &str) -> Result<()> {
    Ok(())
}

fn registers(c: &Connection, name: &str) -> Result<()> {
    c.create_collation(name, |a: &str, b: &str| b.cmp(a))
}

fn database(rows: usize) -> Result<Connection> {
    let c = Connection::open_in_memory()?;
    c.execute_batch("CREATE TABLE t(x)")?;
    for _ in 0..rows {
        c.execute("INSERT INTO t VALUES (zeroblob(10000000))", [])?;
    }
    Ok(c)
}

fn main() -> Result<()> {
    // 1 and 2: the time of one call, with no data and with 100 MB
    for rows in [0, 10] {
        let c = database(rows)?;
        c.collation_needed(registers_nothing)?;
        let start = Instant::now();
        for _ in 0..100 {
            assert!(c.prepare("SELECT 'a' = 'b' COLLATE nosuch").is_err());
        }
        println!("{rows} rows: {:?} each", start.elapsed() / 100);
    }
    // 3: run the program under `ulimit -v 1048576`
    let c = database(42)?;
    c.collation_needed(registers)?;
    let r = c.query_row("SELECT 'a' < 'b' COLLATE turned", [], |r| r.get::<_, i64>(0));
    println!("{r:?}");
    Ok(())
}
```

The program combines three cases of the check's probe and was not run by itself. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-3/repro/collation-needed-copies-instance.sh`; it runs the cases `collation_needed_empty_db_speed`, `collation_needed_100mb_db_speed` and `collation_needed_420mb_limit_1gib` of the check's probe.

## Expected (original SQLite)

The value of the original in each CI row (case, value). Each speed case ran twice:

```
collation_needed_empty_db_speed	all_failed=true 2.3 us each (100000 calls), all_failed=true 2.3 us each (100000 calls)
collation_needed_100mb_db_speed	all_failed=true 2.3 us each (100000 calls), all_failed=true 2.2 us each (100000 calls)
collation_needed_420mb_limit_1gib	first=0 second=0 rows=42
```

## Actual (ox-sqlite)

```
collation_needed_empty_db_speed	all_failed=true 598.5 us each (25063 calls), all_failed=true 599.6 us each (25018 calls)
collation_needed_100mb_db_speed	all_failed=true 78047.6 us each (193 calls), all_failed=true 78929.0 us each (191 calls)
collation_needed_420mb_limit_1gib	first=err(no such collation sequence: turned) second=err(no such collation sequence: turned) rows=42
```

- With no data, a call is about 260 times slower. With 100 MB in the in-memory database it is about 34000 times slower: 78 ms for each call.
- Under `ulimit -v` of 1 GiB with 420 MB of data, the callback's collation is not there afterwards. The error says that the collation does not exist, not that memory is missing.

The control cases with 300 MB are the same on both sides, with the limit of 1 GiB and without a limit: a callback that adds the collation works there.

## Why a user would hit this

A program adds its collations only when a statement needs them, with `collation_needed`. If the callback adds the collation, the price is paid once for each collation of a connection. If the callback does not know the name, it is paid at every prepare of such a statement. The large numbers need much data in memory, such as an in-memory database.

## Suspected area

By the code, not run: `Connection::collation_needed` in `crates/ox-rusqlite/src/lib.rs` calls the closure through `with_lent_connection`. That function copies the memory in use of the instance (`Library::detach`), runs the closure on the copy, and copies it back (`Library::rejoin`). When the system has no room for the copy, `Core::copied` in `crates/ox-sqlite/src/crt/mod.rs` panics with "out of memory", and `collation_needed` catches that panic and ignores it, so the user's callback is never called.

Related, but not the same: #39 (closed) is about a large statement under a memory limit, not about a callback. #61 and #62 (closed) are other slow places of ox-rusqlite.
