**Likelihood:** Feature F × Data D × Defaults S = N (`likelihood:LEVEL`)
**SQLite version:** output of `select sqlite_source_id();`
**ox-sqlite commit:** `git rev-parse --short HEAD` in the ox-sqlite repo
**Found via:** rusqlite tests | sqlx | Diesel | SeaORM | sample DB | SQLite ticket | feature list

## Minimal reproduction

```sql
-- the whole minimized script, self-contained
```

```sh
scripts/diff_run.sh repro.sql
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
