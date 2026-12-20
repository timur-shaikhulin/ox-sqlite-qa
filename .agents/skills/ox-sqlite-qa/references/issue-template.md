**Likelihood:** Feature F × Data D × Defaults S = N (`likelihood:LEVEL`)
**SQLite version:** output of `select sqlite_source_id();`
**ox-sqlite commit:** from the CI summary
**Found by check:** 1 oracle strength | 2 upstream tests | 3 fuzzing | 4 Rust-specific | 5 faults and scale | 6 variant hunt | 7 realistic attack
**Refuted by a fresh agent:** attempted and failed (say in one line what it tried)

## Minimal reproduction

```sql
-- the whole minimized script, self-contained
```

Kept as `regressions/ISSUE_NUMBER.sql`; every CI run checks it.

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

<!-- The sections "Harness output" and "CI logs" (links to the confirming run, the run that found it, and the check's pull request) are appended automatically by the File issue workflow. -->
