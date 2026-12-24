**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Behaviour the original does not define, a probe mistake, a documented difference, and duplicates #27 and #30. rusqlite's open_with_flags calls sqlite3_busy_timeout(db, 5000) after sqlite3_open_v2, which has run the extensions. In ox-rusqlite, Connection::with sets 5 s, then open_c calls auto_extension::run with a lent connection that shares the same busy Arc. docs/ox-rusqlite.md names only the function type of register_auto_extension as different.

## Minimal reproduction

An automatic extension sets a busy timeout of 77 ms. `rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
fn hooking(c: Connection) -> Result<()> {
    c.busy_timeout(Duration::from_millis(77))
    // (the case also sets hooks, a collation, a function and a temp table)
}

// (rusqlite: registered through init_auto_extension)
rusqlite::auto_extension::register_auto_extension(hooking)?;
let c = Connection::open("a.db")?;
c.query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0))?;
```

Kept as `checks/6-variant-hunt-4/repro/auto-extension-busy-timeout-kept.sh`; it runs the case `auto_extension_hooks` of the check's probe.

## Expected (original SQLite)

The value of the original in each CI row (case, value):

```
auto_extension_hooks	[update(t,4) commit] "n" seven=7 temp=1 timeout=5000
```

## Actual (ox-sqlite)

```
auto_extension_hooks	[update(t,4) commit] "n" seven=7 temp=1 timeout=77
```

Only `timeout` differs. The hooks, the collation, the function and the temporary table of the extension work the same on both sides.

## Why a user would hit this

A program that moves from rusqlite has an automatic extension that sets a short busy timeout. There it had no effect, and a connection waited up to 5 seconds for a lock. Here a statement gives up after the short time, so `database is locked` can appear where it did not before.

## Suspected area

By the code: `InnerConnection::open_with_flags` of rusqlite (`src/inner_connection.rs`) calls `sqlite3_busy_timeout(db, 5000)` after `sqlite3_open_v2`, which has already run the automatic extensions. In `crates/ox-rusqlite/src/lib.rs`, `Connection::with` sets the 5 seconds first, and `Connection::open_c` runs the extensions afterwards (`auto_extension::run`).
