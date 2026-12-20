# Check 5: failures and large databases

> Everything on this page runs in CI on Linux x64, from `checks/NAME/run.sh` of the check's pull request (see SKILL.md). Nothing here is run on your machine. One pull request covers one bounded part of this page; long jobs are split so each stays under 5 hours.

**Question:** what happens when memory, the disk or the power fails, and when the database gets big? SQLite spends a large part of its testing here. These bugs lose users' data.

## Each engine reads the other's files

Run `scripts/cross_check.sh` on scenarios from `corpus/kept/` and `regressions/`. A file written by ox-sqlite must pass the original's `PRAGMA integrity_check` and dump identically, and the reverse. Do not trust ox-sqlite's own integrity check alone: another rewrite corrupted every database that grew past 1 GB while its own check stayed green.

## Size

Run without any fault injection, so that databases can actually grow:

- past 1 GB (the pending-byte page), and past 2 GB and 4 GB file offsets if disk allows;
- every page size from 512 to 65536;
- rows that overflow a page, blobs of many megabytes, tables with thousands of columns' worth of data, very deep B-trees, heavy delete-then-insert churn, `VACUUM` and `auto_vacuum` in both modes.

Compare file bytes and cross-check after each stage.

## Out of memory

SQLite can fail the Nth allocation (`sqlite3_test_control` with the fault-injection hooks, or a custom allocator set with `sqlite3_config`). For a scenario, fail allocation 1, 2, 3, ... until it completes, on both engines. Each run must return the same error as the original, leak nothing, and leave a database that passes the original's integrity check.

## I/O errors and full disk

Use a VFS shim that fails the Nth read, write, sync or truncate, and one that reports a full disk. Same rule: same error as the original, and the database intact afterwards.

## Crash and power loss

Kill the process at the Nth write or sync (or snapshot the file and journal at that point), then reopen with each engine. The database must recover to the state before or after the transaction, never in between, in rollback-journal mode and in WAL mode. Also: a crash during recovery itself.

## Result

`reports/faults-and-scale.md` with what ran and to which N. Bugs here are scored at least `likelihood:medium` when data is lost or a file is corrupted with default settings. If the fault hooks are not available in the ox-sqlite build, open a `qa-gap` issue and do the size and cross-check parts meanwhile.
