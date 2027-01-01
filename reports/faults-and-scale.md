# Faults and scale report

- Pull request: #9 (`checks/faults-and-scale/run.sh`, dual-engine `fs-probe` + Python harness)
- CI run: https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/50824547384
- SQLite version: `3.55.0` (`2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`)
- `ox-sqlite` commit: `012d0830245c456a8e5a2360ef899294aa03347d`
- Total distinct findings: `0`

## Scale (>1 GiB, >2 GiB, and >4 GiB)

| Case | Database size (bytes) | Checks | Result |
|---|---:|---|---|
| `scale-1g` (past `0x40000000` pending-byte page) | `1,186,066,432` | 6/6 (`size_gt_1g`, pre/post churn summary, `integrity_check`, exact file size match, bidirectional cross-check) | `SAME` |
| `scale-2g` (past `0x80000000` / `i32::MAX`) | `2,273,382,400` | 3/3 (`ox` write, `orig` readonly `integrity_check` + boundary rows, `ox` reopen) | `SAME` |
| `scale-4g` (past `0x1_0000_0000` / `u32::MAX`) | `4,408,299,520` | 3/3 (`ox` write, `orig` readonly `integrity_check` + boundary rows, `ox` reopen) | `SAME` |

## Page sizes, schema shape, and large `VACUUM`

27/27 `SAME` with byte-for-byte SHA-256 database equality and bidirectional cross-checks:

- All 8 page sizes (`512`, `1024`, `2048`, `4096`, `8192`, `16384`, `32768`, `65536`) × 3 `auto_vacuum` modes (`NONE`, `FULL`, `INCREMENTAL`) with overflow rows, 2–4 MiB blobs, delete/reinsert churn, `PRAGMA incremental_vacuum(50)`, and `VACUUM` (24/24 `SAME`).
- 1,000-column table (`c0..c999`, 200 rows, composite index, `VACUUM`): `SAME` (`843,776` bytes).
- Deep B-tree (`page_size=512`, 15,000 rows, 80% delete, 4,000 reinsert): `SAME` (`12,489,216` bytes).
- 80 MB database `VACUUM` (800 × ~98 KiB rows, delete 400, `VACUUM`): `SAME` (`39,636,992` bytes).

## Out of memory (`sqlite3_hard_heap_limit64` sweep)

72/72 `SAME` across 6 workloads (`ddl_idx`, `sort_group`, `join_cte_win`, `fts5_match`, `json_agg`, `wal_ckpt`) × 12 tight heap budgets (`16 KiB` to `2 MiB`). Every run matched original SQLite's `OK`/`NOMEM` threshold identically, passed original SQLite's `PRAGMA integrity_check` (`ok`), panicked `0` times, and reported `ox_mem_after = 0` after closing the database.

## Disk-full (`ENOSPC`) and file-size limit (`RLIMIT_FSIZE`)

11/11 `SAME`:

- Real 512 KiB Linux `tmpfs` (`ENOSPC`): `DELETE`, `WAL`, and `VACUUM` runs all returned `FULL` identically on both engines and recovered `ok` with all pre-transaction rows intact.
- `RLIMIT_FSIZE` (`EFBIG`, `SIGXFSZ` ignored) at `64K`, `128K`, `256K`, `512K` in `DELETE` and `WAL` modes (8 cases): all returned `IOERR` identically on both engines and recovered `ok` with all pre-transaction rows intact.

## Crash recovery, corrupted journals/WALs, and `PRAGMA mmap_size`

| Group | Cases | Result |
|---|---:|---|
| Hot rollback journals (`DELETE`, `TRUNCATE`, `PERSIST`) | 3 | 3/3 `SAME` |
| Truncated / bit-flipped hot journals | 20 | 20/20 `SAME` |
| Uncheckpointed WAL recovery (`wal=49,472` bytes, 12 frames, no `-shm`) | 1 | 1/1 `SAME` |
| Corrupted `-wal` mutants (6 modes incl. checksum-recomputed payload/header flips) | 150 | 150/150 `SAME` |
| `PRAGMA mmap_size=67108864` (`DELETE`, `WAL`) | 2 | 2/2 `SAME` |

## Remaining gaps

- The Nth allocation, read, write, sync and truncate are now done for each N, every night: `checks/5-nth-failure` (run 53180222621 on ox-sqlite 0.2.1: none found). Not done there: failures of open, delete, rename, locks, `stat`, `mkdir`, `rmdir` and `mmap`; two faults at different places in one run; a loss of power after a failed sync; a second connection at the same time; Windows and macOS. Its README has the whole list.
