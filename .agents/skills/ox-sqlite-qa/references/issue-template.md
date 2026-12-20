**Likelihood:** Feature F × Data D × Defaults S = N (`likelihood:LEVEL`)
**SQLite version:** output of `select sqlite_source_id();`
**ox-sqlite commit:** `git rev-parse --short HEAD` in the ox-sqlite repo
**Found by check:** 1 oracle strength | 2 upstream tests | 3 fuzzing | 4 Rust-specific | 5 faults and scale | 6 variant hunt | 7 realistic attack
**Refuted by a fresh agent:** attempted and failed (say in one line what it tried)

## Minimal reproduction

```sql
-- the whole minimized script, self-contained
```

```sh
scripts/diff_run.sh regressions/ISSUE.sql   # or the command that shows the bug
```

## Expected (original SQLite)

```
verbatim output, error or file hash of the original
```

## Actual (ox-sqlite)

```
verbatim output, error or file hash of ox-sqlite
```

## Why a user would hit this

One or two sentences on a realistic situation that triggers it.

## Suspected area

Optional: the SQLite source file or function the repro points to. No fix.
