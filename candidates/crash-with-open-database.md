**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 2 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 8 real projects (the test `dropped_span_count_survives_a_crash_after_flush` of iii)
**Refuted by a fresh agent:** attempted: it compared every number with the logs, looked for documentation, a duplicate and a fault of the harness, and read the kernel's and systemd's source. The slowness stood; it corrected seven statements, among them the scope and what a connection pool costs

## Minimal reproduction

A process with open databases crashes, on a Linux system where core dumps go to systemd-coredump (`/proc/sys/kernel/core_pattern` starts with `|` and names it). Built with `--release`.

```rust
use rusqlite::Connection;
use std::{process::Command, time::Instant};

fn main() {
    if let Some(databases) = std::env::args().nth(1) {
        let mut open = Vec::new();
        for _ in 0..databases.parse().unwrap() {
            let db = Connection::open_in_memory().unwrap();
            db.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES(1)").unwrap();
            open.push(db);
        }
        std::process::abort();
    }
    for databases in ["0", "1", "3"] {
        let start = Instant::now();
        let status = Command::new(std::env::current_exe().unwrap()).arg(databases).status().unwrap();
        println!("crash with {databases} open databases: {status}; over within 2 s: {}", start.elapsed().as_secs() < 2);
    }
}
```

`rusqlite` is rusqlite 0.43.0 over SQLite 3.55.0 for the expected output, and `ox-rusqlite` under the same name for the actual one.

Kept as `checks/8-real-projects/repro/crash-with-open-database.sh`.

## Expected (original SQLite)

```
crash with 0 open databases: signal: 6 (SIGABRT) (core dumped); over within 2 s: true
crash with 1 open databases: signal: 6 (SIGABRT) (core dumped); over within 2 s: true
crash with 3 open databases: signal: 6 (SIGABRT) (core dumped); over within 2 s: true
```

## Actual (ox-sqlite)

```
crash with 0 open databases: signal: 6 (SIGABRT) (core dumped); over within 2 s: true
crash with 1 open databases: signal: 6 (SIGABRT) (core dumped); over within 2 s: false
crash with 3 open databases: signal: 6 (SIGABRT) (core dumped); over within 2 s: false
```

Measured on GitHub's `ubuntu-24.04` runner (Ubuntu 24.04.5, systemd-coredump 255 with its default settings), two runs for each time:

| Open databases, each with one row | original: crash takes | ox-sqlite: crash takes | original: written to the disk | ox-sqlite: written to the disk |
|---|---|---|---|---|
| 0 | 0.08, 0.08 s | 0.07, 0.08 s | – | – |
| 1 | 0.09, 0.13 s | 10.15, 10.26 s | 5 MB | 2536 MB |
| 3 | 0.11, 0.13 s | 38.07, 38.34 s | 5 MB | 11228 MB |

The times are from run 51667450960. The amounts are from another run, 51668951869, one measurement each, from `/proc/diskstats`: all that the machine wrote, including a small fsync probe that ran alongside. There the crashes with ox-sqlite took 12.2 s and 49.9 s. The core dump that is kept is small (under 1 MB): what is written is systemd-coredump's temporary file.

The cause is the size of the memory, not SQLite's work: a program without a database that holds `vec![0u8; 4 << 30]` and never touches it takes 10.1 to 10.8 s to crash with either engine. Where core dumps go to a file (`core_pattern` without `|`), the kernel leaves holes in it, and the crash with ox-sqlite took 0.19 s (1 database) and 0.53 s (3 databases).

## Why a user would hit this

A service or an application crashes: `panic = "abort"`, a fault in a C library, an assertion. Until the dump is complete the process is not gone, so its parent or supervisor waits, and the restart comes 10 to 13 s later for each open database (measured with 1 and 3). Connections of one process to the same file share one instance and count once, so this grows with the number of different files and in-memory databases, for example one file per tenant. Meanwhile gigabytes are written to the disk, and other programs feel it.

iii's test, whose child process aborts with its trace archive open, took 29.9 s instead of 0.3 s (whole test, the faster of two rounds, run together with two other tests). One of those two, `long_backlog_is_progress_not_degradation`, has no crash and took 29.2 s instead of 1.6 s in that run; alone it took 1.6 s with ox-sqlite and 1.1 s with the original (run 51668961226).

It needs a crash and a system whose core dump program reads the whole dump, as systemd-coredump does (measured here; GitHub's image installs it). Ubuntu's own default, apport, was not measured; by its source it does not read the dump of a program that is not from a package when the core limit is 0. So it is rated low.

README.md says that an instance "sets aside up to 4 GiB of address space" and names what makes it real memory (a global allocator without `alloc_zeroed`, `MALLOC_PERTURB_`, `mlockall`). It says nothing about core dumps, where the memory is not made real but is still written out in full, as zeros.

The owner decided in ox-sqlite#41 to keep the 4 GiB as a known limitation, without a new dependency. This consequence was not known then; if the decision stands, a line in README's list would settle this report.

## Suspected area

`library_memory` in `crates/ox-sqlite/src/crt/mod.rs`: each instance's memory is nearly 4 GiB of zero pages from the start. The kernel can leave a mapping out of core dumps (`MADV_DONTDUMP`), but std offers no safe call for it, so it needs a dependency or `unsafe`. Not tried.
