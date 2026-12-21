**Likelihood:** Feature 3 × Data 2 × Defaults 3 = 18 (`likelihood:high`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916` (3.55.0)
**ox-sqlite commit:** `012d0830245c456a8e5a2360ef899294aa03347d`
**Found by check:** 7 realistic attack
**Refuted by a fresh agent:** attempted and failed (verified compile-option parity, API preconditions, orig/ox symmetry, absence of C UB, linear-memory threat model, and non-duplication with #4)

## Minimal reproduction

Confirmed by `checks/realistic-attack/repro_null_write_panic.sh` (exits non-zero while any case panics or while `sqlite3_deserialize` under `sqlite3_hard_heap_limit64(4096)` fails to return `SQLITE_NOMEM (7)` cleanly).

1. Default settings, 60 MB BLOB via `ox-rusqlite`:

```rust
let conn = ox_rusqlite::Connection::open_in_memory()?;
conn.execute_batch("CREATE TABLE b(x BLOB);")?;
let big = vec![0u8; 60_000_000];
conn.execute("INSERT INTO b VALUES (?1)", [&big])?; // panics: write through a null pointer
```

2. Default settings, 60 MiB inputs via `ox-sqlite` safe API (`sqlite3_bind_blob`, `sqlite3_bind_text`, `sqlite3_prepare_v2`):

```rust
let mut lib = Library::new();
let db = lib.sqlite3_open_v2(":memory:", rw_create, None)?;
let (st, _) = lib.sqlite3_prepare_v2(db, Some(b"INSERT INTO t VALUES (?1);"))?;
lib.sqlite3_bind_blob(st.unwrap(), 1, Some(&vec![0u8; 60 * 1024 * 1024]))?; // panics
```

3. Tiny serialized database (8 KiB) under `sqlite3_hard_heap_limit64(4096)` (independent of #4):

```rust
let mut lib = Library::new();
let db = lib.sqlite3_open_v2(":memory:", rw_create, None)?;
let mut buf = serialized_8kb_db.clone();
lib.sqlite3_hard_heap_limit64(4096);
let _ = lib.sqlite3_deserialize(db, Some("main"), Some(&mut buf), sz, DeserializeFlags::SQLITE_DESERIALIZE_READONLY); // panics
```

## Expected (original SQLite)

Original SQLite handles all cases without crashing or panicking:

```
deserialize_under_tight_heap_limit: orig=rc=7
deserialize_60mb_fresh_conn:        orig=rc=0 ic=ok
bind_blob_60mb_fresh_conn:          orig=rc=0 step=101 len=62914560
bind_text_60mb_fresh_conn:          orig=rc=0 step=101 len=62914560
prepare_60mb_fresh_conn:            orig=rc=0 step=100 len=62914560
```

## Actual (ox-sqlite)

All cases panic inside `ox-sqlite`'s safe Rust API layer instead of returning `Result::Err(Error)` with `SQLITE_NOMEM (7)`:

```
thread panicked at ox-sqlite/src/crt/mod.rs:521:9:
write through a null pointer
```

This is distinct from #4 (`error-differs`): #4 tracks queries returning `SQLITE_NOMEM (7)` cleanly inside `sqlite3_step` above ~55 MiB on a fresh connection, whereas this issue tracks unchecked `Ptr::NULL` writes inside the safe-API marshaling wrappers escalating allocation failure into a process panic. Fixing #4 alone still leaves the `sqlite3_deserialize` + `sqlite3_hard_heap_limit64(4096)` panic unfixed, and fixing the wrapper null checks eliminates the panics across all five cases even while #4 remains open.

## Why a user would hit this

Any Rust application using `ox-sqlite` or `ox-rusqlite` with default settings that binds or prepares a single value or SQL statement larger than ~55 MiB (well within SQLite's default 1 GB `SQLITE_MAX_LENGTH`), or calls `sqlite3_deserialize` when a heap limit or OOM causes allocation to return NULL, suffers an unrecoverable Rust panic instead of a recoverable `Err(SQLITE_NOMEM)`.

## Suspected area

- `ox-sqlite/src/crt/mod.rs`: `new_bytes` (lines 1042–1048) and `new_cstr` (lines 1051–1055) call `self.malloc(...)` and immediately write via `self.bytes_mut(p, s.len()).copy_from_slice(s)` without checking `p.is_null()`, before `catch_unwind` is entered.
- `ox-sqlite/src/lib.rs`: `Library::sqlite3_deserialize` (line 14190) allocates via `engine::sqlite3_malloc64(mem, m, b.len().max(1) as u64)` (even for `SQLITE_DESERIALIZE_READONLY`) and immediately writes `mem.bytes_mut(p, b.len()).copy_from_slice(b)` without checking `p.is_null()`. By source inspection, several other `engine::sqlite3_malloc64` marshaling sites in `ox-sqlite/src/lib.rs` (for example pointer/changeset/FTS5 struct marshaling) follow the same pattern without a `p.is_null()` check, whereas `alloc_record` (line 9643–9644) checks `if !p.is_null()`.
