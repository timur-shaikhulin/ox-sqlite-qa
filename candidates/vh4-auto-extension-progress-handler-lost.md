**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Undefined behaviour in the original (a closure freed when the extension's Connection is dropped). Not so: rusqlite 0.44 keeps it with set_clientdata on the db, and closing a non-owned connection only clears the pointer. Also tried the probe's two registration forms, the control without a handle (SAME by the case counts), and duplicates #61, #78 and #60. In the code, lent() has progress None, and get_interrupt_handle calls sync_progress with no user handler, which replaces the library's.

## Minimal reproduction

An automatic extension sets a progress handler on each new connection. The program then takes an interrupt handle, and the progress handler is never called. `rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
fn progressing(mut c: Connection) -> Result<()> {
    c.progress_handler(1000, Some(|| {
        log("p");
        false
    }))
}

// (rusqlite: registered through init_auto_extension)
rusqlite::auto_extension::register_auto_extension(progressing)?;
let c = Connection::open("a.db")?;
let _h = c.get_interrupt_handle();
c.query_row(
    "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<3000)
     SELECT sum(i) FROM n",
    [],
    |r| r.get::<_, i64>(0),
)?;
```

Kept as `checks/6-variant-hunt-4/repro/auto-extension-progress-handler-lost.sh`; it runs the case `auto_extension_progress_then_interrupt_handle` of the check's probe.

## Expected (original SQLite)

The value of the original in each CI row (case, value):

```
auto_extension_progress_then_interrupt_handle	[p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p p]
```

## Actual (ox-sqlite)

```
auto_extension_progress_then_interrupt_handle	[]
```

Each `p` is one call of the handler. The case `auto_extension_progress`, which is the same without `get_interrupt_handle()`, is the same on both sides.

## Why a user would hit this

A program limits long queries on all its connections with a progress handler that an automatic extension sets. Where it also takes an interrupt handle, for example for a Cancel button, the limit is silently gone.

## Suspected area

By the code, in `crates/ox-rusqlite/src/lib.rs`: the extension gets a second `Connection` value (`Connection::lent`) with an empty `progress` field of its own, and `progress_handler` keeps the handler only in that field. `get_interrupt_handle` calls `sync_progress` on the program's `Connection`, whose `progress` field is empty, and so puts a handler that only looks for interrupts in the library's place. In rusqlite `get_interrupt_handle` does not touch the progress handler.
