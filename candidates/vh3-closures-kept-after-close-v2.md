**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Documented behaviour ('held by the Library until replaced', discussed in the draft), all callers of release_held_for, probe symmetry, controls (SAME), duplicate #70.

## Minimal reproduction

`sqlite3_close_v2` is called while a statement is still open. SQLite then ends the connection when the last statement is finalized. ox-sqlite ends it too, but the closures registered on it stay in the `Library`.

```rust
use ox_sqlite::{FunctionFlags, Library};
use std::sync::Arc;

fn main() {
    let mut l = Library::new();
    let data = Arc::new(()); // what the closure holds
    for _ in 0..3 {
        let db = l.sqlite3_open(":memory:").unwrap();
        l.sqlite3_exec(db, "CREATE TABLE t(a); INSERT INTO t VALUES(1)", None).unwrap();
        let held = data.clone();
        l.sqlite3_create_function(db, "f", 0, FunctionFlags(1),
            Some(Box::new(move |l: &mut Library, c, _: &[_]| { let _ = &held; l.sqlite3_result_int(c.unwrap(), 7) })),
            None, None).unwrap();
        let (st, _) = l.sqlite3_prepare_v2(db, Some("SELECT a FROM t".as_bytes())).unwrap();
        let st = st.unwrap();
        l.sqlite3_step(st).unwrap();
        l.sqlite3_close_v2(db).unwrap();
        l.sqlite3_finalize(st).unwrap(); // the connection is gone now
        println!("still held: {}", Arc::strong_count(&data) - 1);
    }
}
```

This is a short form of the case `zombie_function` and was not run by itself. The outputs below are from the check's probe.

Kept as `checks/6-variant-hunt-3/repro/closures-kept-after-close-v2.sh`; it runs the cases `zombie_function`, `zombie_collation`, `zombie_hooks`, `zombie_by_blob_close` and `zombie_by_backup_finish` of the check's probe.

## Expected (original SQLite)

Each case does the same three times in one process. `live_zombie` is the number of callback data objects not yet freed after `sqlite3_close_v2`, `live_after` the number after the last handle is closed. (case, value):

```
zombie_function	step=100 close_v2=0 live_zombie=1 last=0 live_after=0 step=100 close_v2=0 live_zombie=1 last=0 live_after=0 step=100 close_v2=0 live_zombie=1 last=0 live_after=0
zombie_collation	step=100 close_v2=0 live_zombie=1 last=0 live_after=0 step=100 close_v2=0 live_zombie=1 last=0 live_after=0 step=100 close_v2=0 live_zombie=1 last=0 live_after=0
zombie_hooks	step=100 close_v2=0 live_zombie=7 last=0 live_after=0 step=100 close_v2=0 live_zombie=7 last=0 live_after=0 step=100 close_v2=0 live_zombie=7 last=0 live_after=0
zombie_by_blob_close	close_v2=0 live_zombie=1 last=0 live_after=0 close_v2=0 live_zombie=1 last=0 live_after=0 close_v2=0 live_zombie=1 last=0 live_after=0
zombie_by_backup_finish	step=0 close_v2=0 live_zombie=1 last=0 live_after=0 step=0 close_v2=0 live_zombie=1 last=0 live_after=0 step=0 close_v2=0 live_zombie=1 last=0 live_after=0
```

To be fair: in C these functions have no destructor, so SQLite does not free the data. The C program frees its own data when the connection is gone, and the probe does that. In Rust the closure was given to the `Library`, so the program has nothing left to free it with.

## Actual (ox-sqlite)

```
zombie_function	step=100 close_v2=0 live_zombie=1 last=0 live_after=1 step=100 close_v2=0 live_zombie=2 last=0 live_after=2 step=100 close_v2=0 live_zombie=3 last=0 live_after=3
zombie_collation	step=100 close_v2=0 live_zombie=1 last=0 live_after=1 step=100 close_v2=0 live_zombie=2 last=0 live_after=2 step=100 close_v2=0 live_zombie=3 last=0 live_after=3
zombie_hooks	step=100 close_v2=0 live_zombie=7 last=0 live_after=7 step=100 close_v2=0 live_zombie=14 last=0 live_after=14 step=100 close_v2=0 live_zombie=21 last=0 live_after=21
zombie_by_blob_close	close_v2=0 live_zombie=1 last=0 live_after=1 close_v2=0 live_zombie=2 last=0 live_after=2 close_v2=0 live_zombie=3 last=0 live_after=3
zombie_by_backup_finish	step=0 close_v2=0 live_zombie=1 last=0 live_after=1 step=0 close_v2=0 live_zombie=2 last=0 live_after=2 step=0 close_v2=0 live_zombie=3 last=0 live_after=3
```

Nothing is freed, and each round adds more. The variants:

| Case | Registered with | Last handle closed with |
| --- | --- | --- |
| `zombie_function` | `sqlite3_create_function` | `sqlite3_finalize` |
| `zombie_collation` | `sqlite3_create_collation` | `sqlite3_finalize` |
| `zombie_hooks` | commit, rollback and update hook, progress handler, busy handler, authorizer, `sqlite3_trace_v2` | `sqlite3_finalize` |
| `zombie_by_blob_close` | `sqlite3_create_function` | `sqlite3_blob_close` |
| `zombie_by_backup_finish` | `sqlite3_create_function` | `sqlite3_backup_finish` |

Two control cases are the same on both sides and end with `live_after=0`: `control_finalize_then_close` (the statement is finalized first, then the connection is closed) and `control_zombie_v2` (the same late end, but with `sqlite3_create_function_v2` and `sqlite3_create_collation_v2`).

## Why a user would hit this

A program ported from C, or a wrapper that drops its objects in any order, uses `sqlite3_close_v2` because it allows this order. If it keeps one `Library` and opens many connections, everything its closures hold (buffers, channels, an `Arc` of the application) stays in memory until the `Library` is dropped. The hooks have no `_v2` form that would avoid it.

## Suspected area

By the code, not run: `crates/ox-sqlite/src/lib.rs`. These functions keep the closure with `hold_for(key, db, ...)`. `release_held_for` is called for a connection in `sqlite3_close` and `sqlite3_close_v2` only, when the connection is already gone there. With an open statement it is not gone yet. `sqlite3_finalize`, `sqlite3_blob_close` and `sqlite3_backup_finish`, which end the connection later (`sqlite3LeaveMutexAndCloseZombie` in SQLite's `src/main.c`), do not call it.

The documentation of these functions says that the closure is "held by the `Library` until replaced". It does not say that it outlives its connection, and after a normal close it does not.

Related, but not the same: #70 (copies of the input that were never freed; fixed).

