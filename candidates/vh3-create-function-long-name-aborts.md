**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 1 = 1 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Probe mistake, the memory limit itself, duplicate of #40/#16/#35. create_function_v2 and create_window_function get the same 100 MiB name under the same ulimit and return rc=21, so the limit alone does not explain it. Only sqlite3_create_function builds the format!("{:?}") key from the name's bytes.

## Minimal reproduction

SQLite refuses a function name longer than 255 bytes with `SQLITE_MISUSE` (21). With a name of 100 MiB, under a limit on the address space, `sqlite3_create_function` of ox-sqlite ends the whole process instead.

```rust
use ox_sqlite::*;

fn main() {
    let mut l = Library::new();
    let db = l.sqlite3_open(":memory:").unwrap();
    let name = "a".repeat(100 << 20);
    let r = l.sqlite3_create_function(
        db,
        name.as_str(),
        0,
        FunctionFlags::SQLITE_UTF8,
        Some(Box::new(
            |l: &mut Library, c: Option<Handle<sqlite3_context>>, _: &[Handle<sqlite3_value>]| {
                l.sqlite3_result_int(c.unwrap(), 7)
            },
        )),
        None,
        None,
    );
    println!("{:?}", r.map_err(|e| e.code));
}
```

```sh
ulimit -v 450000 && ./target/release/repro
```

Kept as `checks/6-variant-hunt-3/repro/create-function-long-name-aborts.sh`; it runs the case `function_name_big` of the check's probe.

## Expected (original SQLite)

```
rc=21 live=0 other=[1]
```

## Actual (ox-sqlite)

```
exit=134
```

Exit status 134 is SIGABRT. The program cannot catch it, and no `Result` comes back.

The same name under the same limit gives the same result on both sides (`rc=21 live=0 other=[1]`) with `sqlite3_create_function_v2` and `sqlite3_create_window_function`.

## Why a user would hit this

Hardly ever by accident: the name must be tens of megabytes long and memory must be limited. It matters for a program that takes function names from outside and relies on SQLite to refuse bad ones.

## Suspected area

By the code, not run: `Library::sqlite3_create_function` in `crates/ox-sqlite/src/lib.rs` first makes a text key with `format!("... {:?} ...")` from the bytes of the name. That writes every byte as a number with a comma and a space ("97, "), so the key of this name needs about 400 MiB, and Rust ends the process when that allocation is refused. CI does not show the message of the abort. `sqlite3_create_function_v2` and `sqlite3_create_window_function` make no such key. `sqlite3_create_collation` and `sqlite3_rtree_geometry_callback` make one from their name too; no CI case tested them with a long name.

Related, but not the same: #40 (closed) is an abort under a memory limit when a connection is opened, and #35 (closed) is about the error codes of parameters that are too large.
