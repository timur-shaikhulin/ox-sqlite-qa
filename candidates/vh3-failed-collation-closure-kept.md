**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: SQLite's documented behaviour (xDestroy is not called on failure), the probe disposing of the data by hand for the original, duplicate of #70. The draft discloses both. In ox-sqlite the closure is moved into the Library and does not come back, and sqlite3_create_collation frees its objects on failure while _v2 does nothing.

## Minimal reproduction

A collation cannot be replaced while a statement is running. The call fails with `SQLITE_BUSY`, as in SQLite, but the new closure is never dropped, not even when the connection is closed.

```rust
use ox_sqlite::{Library, TextEncoding};
use std::sync::Arc;

fn main() {
    let mut l = Library::new();
    let db = l.sqlite3_open(":memory:").unwrap();
    l.sqlite3_exec(db, "CREATE TABLE t(a); INSERT INTO t VALUES('a'),('b')", None).unwrap();
    l.sqlite3_create_collation_v2(db, "revc", TextEncoding(1),
        Some(Box::new(|_: &mut Library, a: &[u8], b: &[u8]| b.cmp(a) as i32))).unwrap();
    let (st, _) = l.sqlite3_prepare_v2(db, Some("SELECT a FROM t ORDER BY a COLLATE revc".as_bytes())).unwrap();
    let st = st.unwrap();
    l.sqlite3_step(st).unwrap();

    let data = Arc::new(()); // what the second closure holds
    let held = data.clone();
    let r = l.sqlite3_create_collation_v2(db, "revc", TextEncoding(1),
        Some(Box::new(move |_: &mut Library, a: &[u8], b: &[u8]| { let _ = &held; b.cmp(a) as i32 })));
    println!("rc={:?}", r.map_err(|e| e.code)); // SQLITE_BUSY (5)
    l.sqlite3_finalize(st).unwrap();
    l.sqlite3_close(db).unwrap();
    println!("still held: {}", Arc::strong_count(&data) - 1);
}
```

This is a short form of the case `collation_v2_busy` and was not run by itself. The outputs below are from the check's probe. The case `collation_v2_bad_encoding` makes the call fail with the encoding 99 instead (`SQLITE_MISUSE`).

Kept as `checks/6-variant-hunt-3/repro/failed-collation-closure-kept.sh`; it runs the cases `collation_v2_bad_encoding` and `collation_v2_busy` of the check's probe.

## Expected (original SQLite)

`live` is the number of callback data objects not yet freed after the failed call, `live_closed` the number after the connection is closed. (case, value):

```
collation_v2_bad_encoding	rc=21 live=0 close=0 live_closed=0
collation_v2_busy	step=100 rc=5 errcode=5 errmsg=unable to delete/modify collation sequence due to active statements live=1 step=100 close=0 live_closed=0
```

To be fair: SQLite itself does not free the data here. Its documentation says that "the xDestroy callback is not called if the sqlite3_create_collation_v2() function fails", and that the application should "dispose of the application data pointer themselves". The probe does that for the original. In ox-sqlite the closure was given away with the call and does not come back with the error, so the program cannot do it.

## Actual (ox-sqlite)

```
collation_v2_bad_encoding	rc=21 live=1 close=0 live_closed=1
collation_v2_busy	step=100 rc=5 errcode=5 errmsg=unable to delete/modify collation sequence due to active statements live=2 step=100 close=0 live_closed=1
```

The result codes and messages are the same. One closure is left in each case, also after the connection is closed.

The control case `function_v2_refused` is the same on both sides: when `sqlite3_create_function_v2` fails, its closures are dropped (`live=0`).

## Why a user would hit this

A program registers its collations again on a connection that still has a query running, gets `SQLITE_BUSY` and tries again later. Each failed try leaves its closure, and all that it holds, in the `Library` until the `Library` is dropped.

## Suspected area

By the code, not run: `Library::sqlite3_create_collation_v2` in `crates/ox-sqlite/src/lib.rs`. It gives the engine a destructor that drops the closure, and does nothing more when the call fails. `createCollation` in SQLite's `src/main.c` does not call the destructor when it fails, unlike `sqlite3_create_function_v2`. `sqlite3_create_collation` and `sqlite3_create_collation16` do drop the closure on failure.

`Connection::create_collation` of ox-rusqlite calls the same function, so it should be affected too (rusqlite 0.44 drops the closure itself when the call fails). That was not tested.

Related, but not the same: #70 (copies of the input that were never freed; fixed).

