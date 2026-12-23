**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 1 = 1 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Panic in a user callback (it is not: the wrapper writes to an unchecked NULL), duplicate of #16 (there no error return exists; sqlite3_open has one), probe symmetry, control (SAME), the claim about module closures.

## Minimal reproduction

An auto-extension fails and gives an error text of 4 MiB, while the heap limit leaves only 1 MiB. SQLite reports the error without the text. ox-sqlite panics in `sqlite3_open`, and the whole `Library` cannot be used after that, including its other open connections.

```rust
use ox_sqlite::*;
use std::ffi::CString;

fn entry_error(_: &mut Library, _: Option<Handle<sqlite3>>, e: &mut Option<CString>) -> i32 {
    *e = Some(CString::new("a".repeat(4 << 20)).unwrap());
    1
}

fn main() {
    let mut l = Library::new();
    let keep = l.sqlite3_open(":memory:").unwrap();
    l.sqlite3_exec(keep, "CREATE TABLE t(a); INSERT INTO t VALUES(1);", None).unwrap();

    l.sqlite3_auto_extension(Some(entry_error)).unwrap();
    let used = l.sqlite3_memory_used();
    l.sqlite3_hard_heap_limit64(used + (1 << 20));
    let r = l.sqlite3_open(":memory:"); // panics
    println!("{:?}", r.map(|_| ()));
}
```

The C program of the original does the same: its entry point sets the text with `sqlite3_mprintf("%s", ...)`, which returns NULL here.

Kept as `checks/6-variant-hunt-3/repro/auto-extension-error-text-panics-open.sh`; it runs the case `autoext_error_text_over_heap_limit` of the check's probe.

## Expected (original SQLite)

`open` is the failing call. `other` is a query on the connection that was open before, and `again` is a query on a new connection, both after the limit and the auto-extension were removed.

```
open=1 open_msg=automatic extension loading failed:  other=[1] again=[1]
```

## Actual (ox-sqlite)

```
open=PANIC ox-sqlite: sqlite3_open stopped on a checked access in the translated engine (write through a null pointer). A handle used after it was freed (finalized, closed, deleted) is the caller's error; otherwise this is a fault of the translation, not of your program: please report it at https://github.com/timur-shaikhulin/ox-sqlite/issues with this message. other=err 2 not an error again=open err 2
```

The control case with a short error text is the same on both sides.

## Why a user would hit this

Rarely: it needs an auto-extension that fails and a memory limit that its error text does not fit. The program expects an error from `sqlite3_open`. It gets a panic, and the connections that were already open are lost with it.

## Suspected area

By the code, not run: the closure made in `Library::sqlite3_auto_extension` in `crates/ox-sqlite/src/lib.rs` copies the error text to a block from `sqlite3_malloc64` and does not check for NULL. The closures for `xCreate` and `xConnect` in `sqlite3_create_module_v2` copy their error text in the same way; no CI case reached them.

Related, but not the same: #16 (closed) is about parameters of API functions. Its fix leaves a panic only for functions that cannot return an error, and `sqlite3_open` can.
