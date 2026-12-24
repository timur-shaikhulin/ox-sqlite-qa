**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 1 = 1 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Quotes: all four lines match core.tsv verbatim, and the quotation from the fix comment on #16 is verbatim. Nondeterminism: DIFF, not FLAKY. Probe fault: both engines register an equivalent tokenizer whose xCreate returns an error, under the same limits; nomem_fts5_function is SAME. Code: in lib.rs both functions copy the method table with engine::sqlite3_malloc64 (24 and 32 bytes), a NULL sets `short`, and `short` leads to panic!("... out of memory for a parameter"), which goes through engine_fault and m.stopped(). The name's copy uses the runtime's own malloc, not sqlite3_malloc64, which fits xCreateFunction not panicking. Documented limit or owner decision: #16 accepts a panic only for 'The few functions that can say neither'; both functions return i32 result codes, so the decision does not cover them.

## Minimal reproduction

A tokenizer for FTS5 is registered while no memory is left. SQLite's `xCreateTokenizer` returns `SQLITE_NOMEM` (7). In ox-sqlite the call panics, although it returns a result code too.

1. Open a connection and get its `fts5_api` with `SELECT fts5(?1)`.
2. Set the limit to what is in use: `l.sqlite3_hard_heap_limit64(l.sqlite3_memory_used())`. The probe tries this and then 8 bytes more each time.
3. Register a tokenizer:

```rust
let t = fts5_tokenizer { xCreate: Some(..), xDelete: Some(..), xTokenize: Some(..) };
let rc: i32 = l.fts5_api_xCreateTokenizer(api, api, "mytokenizer", t); // panics
```

These steps are a short form of the check's probe and were not run by themselves. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-4/repro/fts5-tokenizer-nomem-panics.sh`; it runs the cases `nomem_fts5_tokenizer` and `nomem_fts5_tokenizer_v2` of the check's probe.

## Expected (original SQLite)

Each line is a case and the set of outcomes over all limits. An outcome is the result code of the registration, then the error of a `CREATE VIRTUAL TABLE` that names the tokenizer after the limit is removed. (The probe's tokenizer always fails in `xCreate`, so `error in tokenizer constructor` means that it was registered.)

```
nomem_fts5_tokenizer	{0:err 1 error in tokenizer constructor, 7:err 1 no such tokenizer: NAME} live=0
nomem_fts5_tokenizer_v2	{0:err 1 error in tokenizer constructor, 7:err 1 no such tokenizer: NAME} live=0
```

## Actual (ox-sqlite)

```
nomem_fts5_tokenizer	{0:err 1 error in tokenizer constructor, 7:err 1 no such tokenizer: NAME, PANIC ox-sqlite: fts5_api_xCreateTokenizer: out of memory for a parameter} live=0
nomem_fts5_tokenizer_v2	{0:err 1 error in tokenizer constructor, 7:err 1 no such tokenizer: NAME, PANIC ox-sqlite: fts5_api_xCreateTokenizer_v2: out of memory for a parameter} live=0
```

At some limits ox-sqlite returns 7 as SQLite does, at others it panics.

`xCreateFunction` of the same `fts5_api` gives SQLite's results in the same test (`nomem_fts5_function`).

## Why a user would hit this

Rarely: a program with a memory limit (`sqlite3_hard_heap_limit64`) registers its own FTS5 tokenizer when the limit is reached. It expects an error code and gets a panic.

## Suspected area

By the code, not run: `fts5_api_xCreateTokenizer` and `fts5_api_xCreateTokenizer_v2` in `crates/ox-sqlite/src/lib.rs`. They copy the method table to a block from `sqlite3_malloc64`, which obeys the heap limit. When there is none, they call `panic!` with "out of memory for a parameter". The panic goes through `engine_fault`, which marks the `Library` as stopped.

Related, but not the same: #16 (closed) was about parameters of API functions that do not fit. Its "Suspected area" already names FTS5 structs that are passed without a check for NULL, so this may be taken as a rest of it. Its fix says: "A parameter there is no memory for now gets the function's own answer: `SQLITE_NOMEM` where it returns a result code, NULL where it returns a pointer. The few functions that can say neither still panic". The two functions here return a result code. #78 (closed) was a panic in `sqlite3_open` for an error text.
