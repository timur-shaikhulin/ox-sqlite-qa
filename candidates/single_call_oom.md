**Likelihood:** Feature 3 × Data 2 × Defaults 3 = 18 (`likelihood:high`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916` (3.55.0)
**ox-sqlite commit:** `1eb0dee64d9bbd10ba1ea47e102a6d7fd75f9768`
**Found by check:** 4 Rust-specific
**Refuted by a fresh agent:** attempted and failed (verified compile-option parity, SQLite default limits, ASan/UBSan + determinism, `ci/qa-shell` driver, public docs, and duplicate issues)

## Minimal reproduction

```sql
WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 100000) SELECT length(group_concat(printf('%0600d', n), '')) FROM c;
```

Kept as `regressions/ISSUE_NUMBER.sql`; every CI run checks it.

A second minimal repro of the same root cause (recursive triggers failing with `out of memory (7)` starting at depth 400 and failing with `out of memory (7)` instead of `triggers nested too deep (1)` at depth 1005) is kept alongside it as `regressions/ISSUE_NUMBER_trigger.sql`:

```sql
PRAGMA recursive_triggers = ON;
CREATE TABLE tc(n INTEGER);
INSERT INTO tc VALUES (0);
CREATE TRIGGER tr AFTER UPDATE ON tc WHEN NEW.n < 500 BEGIN UPDATE tc SET n = NEW.n + 1; END;
UPDATE tc SET n = 1;
SELECT n FROM tc;
```

## Expected (original SQLite)

```
rc=0
60000000
```

Verified on both `ORIG_SQLITE3` (127 ms) and `ORIG_SQLITE3_SAN` (ASan + UBSan, `san_rc=0`, zero findings) in CI run `50747126583`. For the recursive trigger repro (`trigger_depth_oom.sql`), original SQLite returns `rc=0`, stdout `500` (`san_rc=0`), and at depth 1005 returns `Runtime error near line 5: triggers nested too deep (1)`.

## Actual (ox-sqlite)

```
rc=1
Runtime error near line 1: out of memory (7)
```

Reproduces identically on both release (173 ms) and `-C overflow-checks=on -C debug-assertions=on` builds in CI run `50747126583`. For `trigger_depth_oom.sql`, `ox-sqlite` fails starting at depth 400 (`rc=1`, stdout `0`, update rolled back, stderr `Runtime error near line 5: out of memory (7)`) and reports `out of memory (7)` instead of `triggers nested too deep (1)` at depth 1005.

## Why a user would hit this

Any application opening a fresh `ox-sqlite` or `ox-rusqlite` connection with default settings and running a single SQL statement that requires more than ~55 MiB of working heap (for example, aggregating a ~60 MB text or JSON payload with `group_concat`, sorting or materializing large intermediate results, or running recursive triggers past depth ~400) fails immediately with `SQLITE_NOMEM (7)` and rolls back the statement/transaction, even when the host has ample free RAM and the query is well within SQLite's default limits (`SQLITE_MAX_LENGTH=1,000,000,000`, `SQLITE_MAX_TRIGGER_DEPTH=1000`).

## Suspected area

`ox-sqlite/src/crt/mod.rs` (`LIBRARY_MEMORY = 64 << 20` initial linear memory, leaving ~55.7 MiB of heap after globals, stack, and slack) and `ox-sqlite/src/lib.rs` (`Library::parts()` only checks `Core::grown()` between top-level API calls, so linear memory cannot grow mid-call during a single `sqlite3_step`).
