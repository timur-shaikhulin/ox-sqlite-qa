**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 1 = 1 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Quotes: all expected, actual and control lines match core.tsv verbatim. Nondeterminism: DIFF, not FLAKY, in all four cases. Probe fault: both engines run the same sweep (heap limit = memory used + 8*k, limit lifted before the query, new connection each time); function, function16 and geometry pass equivalent callbacks, and the ox-sqlite closures own nothing that could be dropped early. Controls nomem_function_v2_any and nomem_function_utf8 are SAME. Code: in lib.rs sqlite3_create_function, sqlite3_create_function16 and sqlite3_rtree_geometry_callback call m.free_object for the closures whenever r != 0. The translated sqlite3CreateFunc (engine/ir/fns/f2.rs) registers UTF-8, then UTF-16LE, and returns the second error without undoing the first. objects.rs then panics with 'the object was freed'. So the explanation holds.

## Minimal reproduction

A function is registered with `SQLITE_ANY` while memory is short, and the call fails with `SQLITE_NOMEM` (7). SQLite registers such a function once for each of the three text encodings. When the memory ends after the first one, the name exists although the call failed. In SQLite that function works. In ox-sqlite its closure is already dropped: the next SQL statement that calls it panics, and the `Library` cannot be used after that.

```rust
use ox_sqlite::*;

fn main() {
    let name = "n".repeat(200);
    // each time 8 bytes more, until the call succeeds
    for k in 0..=250 {
        let mut l = Library::new();
        let db = l.sqlite3_open(":memory:").unwrap();
        let used = l.sqlite3_memory_used();
        l.sqlite3_hard_heap_limit64(used + 8 * k);
        let r = l.sqlite3_create_function(
            db,
            name.as_str(),
            0,
            FunctionFlags(5), // SQLITE_ANY
            Some(Box::new(
                |l: &mut Library, c: Option<Handle<sqlite3_context>>, _: &[Handle<sqlite3_value>]| {
                    l.sqlite3_result_int(c.unwrap(), 42)
                },
            )),
            None,
            None,
        );
        l.sqlite3_hard_heap_limit64(0);
        let sql = format!("SELECT {name}()");
        // at some of the limits: r is SQLITE_NOMEM, and this panics
        let row = l.sqlite3_exec(db, sql.as_str(), None);
        println!("{:?} {:?}", r.map_err(|e| e.code), row.map_err(|e| e.code));
    }
}
```

This is a short form of the check's probe and was not run by itself. It stops at the first panic; the probe goes on and collects all outcomes. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-4/repro/function-any-freed-after-nomem.sh`; it runs the cases `nomem_function_any`, `nomem_function16_any`, `nomem_function_any_over_utf8` and `nomem_rtree_geometry` of the check's probe.

## Expected (original SQLite)

(`live=` is a counter of the probe and says nothing here.) Each line is a case and the set of outcomes over all limits. An outcome is the result code of the registration, then the answer of a query that calls the function after the limit is removed. `7:[42]` means: the registration failed with `SQLITE_NOMEM`, and the function answers 42.

```
nomem_function_any	{0:[42], 7:[42], 7:err 1 no such function: NAME} live=0
nomem_function16_any	{0:[42], 7:[42], 7:err 1 no such function: NAME} live=0
nomem_function_any_over_utf8	{0:[42], 7:[42]} live=0
nomem_rtree_geometry	{0:[1,2], 7:[1,2], 7:err 1 no such function: NAME} live=0
```

## Actual (ox-sqlite)

The probe cuts the panic's message after 160 characters.

```
nomem_function_any	{0:[42], 7:err 1 no such function: NAME, PANIC ox-sqlite: sqlite3_step stopped on a checked access in the translated engine (#3758096385@0x0: the object was freed). A handle used after it was freed (finalize} live=0
nomem_function16_any	{0:[42], 7:err 1 no such function: NAME, PANIC ox-sqlite: sqlite3_step stopped on a checked access in the translated engine (#3758096385@0x0: the object was freed). A handle used after it was freed (finalize} live=0
nomem_function_any_over_utf8	{0:[42], PANIC ox-sqlite: sqlite3_step stopped on a checked access in the translated engine (#3758096386@0x0: the object was freed). A handle used after it was freed (finalize} live=0
nomem_rtree_geometry	{0:[1,2], 7:err 1 no such function: NAME, PANIC ox-sqlite: sqlite3_step stopped on a checked access in the translated engine (#3758096385@0x0: the object was freed). A handle used after it was freed (finalize} live=0
```

The four cases:

- `nomem_function_any`: `sqlite3_create_function`.
- `nomem_function16_any`: `sqlite3_create_function16`.
- `nomem_function_any_over_utf8`: `sqlite3_create_function`, when a function of that name for UTF-8 is there already. No outcome is left in which the failed call does no harm.
- `nomem_rtree_geometry`: `sqlite3_rtree_geometry_callback`, which always registers for all encodings. The program does not choose `SQLITE_ANY` here.

The same registration with `sqlite3_create_function_v2` gives SQLite's result, and so does `sqlite3_create_function` for UTF-8 alone:

```
nomem_function_v2_any	{0:[42], 7:[42], 7:err 1 no such function: NAME} live=0	{0:[42], 7:[42], 7:err 1 no such function: NAME} live=0
nomem_function_utf8	{0:[42], 7:err 1 no such function: NAME} live=0	{0:[42], 7:err 1 no such function: NAME} live=0
```

## Why a user would hit this

Rarely: the memory must end in the middle of a registration, and the program must go on with the connection after the error. Then a query that SQLite answers stops the whole `Library`, and the panic comes later, from `sqlite3_step`, not from the call that failed.

## Suspected area

By the code, not run: `sqlite3_create_function`, `sqlite3_create_function16` and `sqlite3_rtree_geometry_callback` in `crates/ox-sqlite/src/lib.rs`. When the engine returns an error, they free the closure's object (`free_object`), as if nothing had been registered. In SQLite, `sqlite3CreateFunc` in `main.c` with `SQLITE_ANY` calls itself for UTF-8 and UTF-16LE and returns the error of the second call without taking the first one back. So the engine still has a function that points to the freed object. By the code, a registration with `SQLITE_ANY` can also stop halfway with `SQLITE_BUSY`, when the name exists for UTF-16LE only and a statement is running; this was not tried.

Related, but not the same: #81 (closed) was the opposite, a closure that is never dropped when `sqlite3_create_collation_v2` fails. #16 and #78 (closed) were panics inside the failing call itself.
