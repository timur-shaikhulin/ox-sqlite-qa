**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 2 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: The documented '<3x slower' limit (4.4x is above it), noise (least of three processes with the best of three each, both sides in turns, same DIFF in an earlier run), VFS mismatch, duplicate of #37/#38. The cost per extra step follows from the code: look/probe opens and closes an in-memory database and prepares two pragmas in every step, which the backup_trace case also shows.

## Minimal reproduction

A backup of a file with 40 rows of 400,000 bytes, one page in each step. `rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. This is an excerpt of the probe.

```rust
from.execute_batch("PRAGMA synchronous=OFF; CREATE TABLE t(x)")?;
for _ in 0..40 {
    from.execute("INSERT INTO t VALUES(zeroblob(400000))", [])?;
}
// timed (a new destination file each time, also with synchronous=OFF):
let b = Backup::new(&from, &mut to)?;
while b.step(1)? != StepResult::Done {}
```

Kept as `checks/6-variant-hunt-3/repro/backup-one-page-steps-slow.sh`; it runs the case `time_backup_one_page_steps` of the check's probe.

## Expected (original SQLite)

The time is the least of three processes, each with the best of three runs:

```
time_backup_one_page_steps	26340 us
```

## Actual (ox-sqlite)

```
time_backup_one_page_steps	115905 us (44 tenths of the original)
```

The same backup in steps of 100 pages is the control. It stays below three times the original, so the extra cost comes with the number of steps:

```
time_backup_100_page_steps	14098 us	36309 us (25 tenths of the original)
```

## Why a user would hit this

A program copies a live database in very small steps, so that it blocks others for as short a time as possible. With a pause between the steps, or with larger steps, the difference matters little.

## Suspected area

By the code, not measured separately: each `Backup::step` in `crates/ox-rusqlite/src/lib.rs` first looks at the source (`look`, `probe`, `look_reading`). It opens a new in-memory database, starts and ends a backup into it, closes it, and prepares and runs `PRAGMA page_count` and `PRAGMA data_version`. Only then does it copy the page. rusqlite's `Backup::step` is one call of `sqlite3_backup_step`.

Related, but not the same: #37 (opening and closing connections is slow). Here the program opens nothing between the steps.
