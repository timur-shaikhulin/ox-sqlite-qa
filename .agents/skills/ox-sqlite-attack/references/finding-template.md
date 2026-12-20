# NNN: one-line symptom

- **Category**: wrong result | error differs | crash | file bytes differ | performance
- **Score**: Feature × Data × Defaults = F × D × S = N
- **SQLite version**: from `sqlite_source_id()`
- **ox-sqlite commit**: from `git rev-parse HEAD` in the ox-sqlite repo
- **Seed source**: rusqlite tests | sqlx | Diesel | SeaORM | sample DB | SQLite ticket | feature list

## Reproduce

```sh
scripts/diff_run.sh findings/NNN-short-slug/repro.sql [findings/NNN-short-slug/seed.db]
```

## Original SQLite

What the original printed, returned or wrote (short excerpt).

## ox-sqlite

What ox-sqlite printed, returned or wrote (short excerpt).

## Why a user would hit this

One or two sentences on a realistic situation that triggers it.

## Suspected area

Optional: the SQLite source file or function involved, if the minimized repro points there. No fix.
