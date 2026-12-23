**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Harness (same calls, content and msize on both sides, two runs each), the 4 GiB limit, duplicate of #26, nondeterminism. Both blocks (3.6 GB) fit the limit, the control with a small second block is SAME, and M::realloc has an in-place path only for new_k > k; a shrink always takes a new block first.

## Minimal reproduction

Two blocks of 3.6 GB together, and the first one is made smaller. The steps in the C API (ox-sqlite: the functions of the same name of `ox_sqlite::Library`):

```c
void *a = sqlite3_malloc64(2100000000);
void *b = sqlite3_malloc64(1500000000);
void *p = sqlite3_realloc64(a, 1000000000);  /* smaller than before */
/* SQLite: p has 1000000000 bytes and the old content; ox-sqlite: p is NULL */
```

Kept as `checks/6-variant-hunt-3/repro/shrink-large-block-fails.sh`; it runs the case `shrink_large_block_near_4gib` of the check's probe.

## Expected (original SQLite)

```
shrunk msize=1000000000 kept=true
```

## Actual (ox-sqlite)

```
realloc to a smaller size failed
```

The control `control_shrink_large_block_with_room` (the second block has 1,000 bytes) is the same on both sides: `shrunk msize=1000000000 kept=true`.

Both blocks fit into the documented 4 GiB, and the call asks for less memory than is in use. SQLite's documentation allows `sqlite3_realloc64` to return NULL when there is not enough memory, and the old block then stays valid. So nothing is lost, but the program cannot give memory back this way.

## Why a user would hit this

Rarely: a program that uses `sqlite3_malloc64` and `sqlite3_realloc64` for its own buffers, reserves a very large one and then cuts it to the size it needs, while the instance is nearly full. No SQL statement that does this was found.

## Suspected area

By the code: `realloc` in `crates/ox-sqlite/src/crt/mod.rs`. A large block stays in place when it keeps its number of chunks or grows into free chunks after it (`new_k > k`). When it gets smaller, a second block is taken, the content is copied, and only then is the old block freed. So for a moment both are needed.

Related, but not the same: #26 (fixed) was about freed blocks that were not used again. Here no block was freed.
