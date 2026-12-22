**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `777673838b67f50f1b4526739cd6e19484f79033`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (checked that the fork rows ran before the script changed any kernel setting, the probe's allocator against the `GlobalAlloc` contract (the default `alloc_zeroed` is legal), jemalloc and mimalloc controls, the documented "at most 4 GiB" maximum, and #15, #16, #26)

## Minimal reproduction

A process with 8 idle in-memory databases can no longer fork (default settings, on the CI runner; a machine with more memory needs more databases). Each in-memory database and each database file has an instance of its own:

```rust
use std::os::unix::process::CommandExt;

fn main() -> ox_rusqlite::Result<()> {
    let mut held = Vec::new();
    for _ in 0..8 {
        let db = ox_rusqlite::Connection::open_in_memory()?;
        db.execute_batch("PRAGMA synchronous=OFF; CREATE TABLE IF NOT EXISTS t(a INTEGER PRIMARY KEY, b TEXT); INSERT OR REPLACE INTO t VALUES(1,'x')")?;
        held.push(db);
    }
    let mut c = std::process::Command::new("true");
    c.uid(unsafe { libc::getuid() }); // makes std fork
    println!("{:?}", c.status().map_err(|e| e.raw_os_error()));
    Ok(())
}
```

With a global allocator that implements only `alloc` and `dealloc`, one connection makes 4 GiB resident:

```rust
use std::alloc::{GlobalAlloc, Layout, System};

struct Wrapper;
unsafe impl GlobalAlloc for Wrapper {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { System.alloc(l) }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { System.dealloc(p, l) }
}
#[global_allocator]
static A: Wrapper = Wrapper;

fn main() -> ox_rusqlite::Result<()> {
    let db = ox_rusqlite::Connection::open_in_memory()?;
    db.execute_batch("CREATE TABLE t(a)")?;
    for l in std::fs::read_to_string("/proc/self/status").unwrap().lines() {
        if l.starts_with("VmHWM") { println!("{l}"); }
    }
    Ok(())
}
```

CI reruns it from `checks/6-variant-hunt/repro/connection-takes-4gib-up-front.sh`.

## Expected (original SQLite)

```
default/spawn_with_8	command=ok command_uid=ok fork=ok [ms=2 rss_mb=4 peak_rss_mb=4 vm_size_mb=11 vm_peak_mb=11 committed_delta_mb=0 largest_vma_mb=0]
default/spawn_with_32	command=ok command_uid=ok fork=ok [ms=4 rss_mb=5 peak_rss_mb=5 vm_size_mb=11 vm_peak_mb=11 committed_delta_mb=0 largest_vma_mb=1]
alloc_counting/open_1_memory	ok [ms=0 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 opened=1]
alloc_counting/open_2_memory	ok [ms=0 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 opened=2]
alloc_counting/cycle_10_file	ok sum=10 [ms=0 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 ]
alloc_counting/cycle_10_memory	ok sum=10 [ms=0 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 ]
perturb/open_1_memory	ok [ms=0 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 opened=1]
perturb/cycle_3_memory	ok sum=3 [ms=0 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 ]
mlockall_unlimited/open_1_memory	ok [ms=0 rss_mb=10 peak_rss_mb=10 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 opened=1]
mlockall_limit_1G/open_1_memory	ok [ms=0 rss_mb=10 peak_rss_mb=10 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 opened=1]
overcommit_2/open_1_memory	ok [ms=0 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 opened=1]
overcommit_2/open_3_memory	ok [ms=0 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 opened=3]
overcommit_2/open_8_memory	ok [ms=0 rss_mb=4 peak_rss_mb=4 vm_size_mb=11 vm_peak_mb=11 committed_delta_mb=0 opened=8]
overcommit_2/spawn_with_3	command=ok command_uid=ok fork=ok [ms=2 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 largest_vma_mb=0]
overcommit_2/neighbor_6GB_beside_3	neighbor ok [ms=2 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 ]
thp_always/rss_per_connection_500	ok opened=500 [ms=29 rss_mb=18 peak_rss_mb=18 vm_size_mb=25 vm_peak_mb=25 committed_delta_mb=14 per_conn_kb=32]
```

## Actual (ox-sqlite)

```
default/spawn_with_8	command=ok command_uid=error 12 fork=error 12 [ms=4 rss_mb=11 peak_rss_mb=11 vm_size_mb=32778 vm_peak_mb=36874 committed_delta_mb=32767 largest_vma_mb=32767]
default/spawn_with_32	command=ok command_uid=error 12 fork=error 12 [ms=11 rss_mb=17 peak_rss_mb=17 vm_size_mb=131080 vm_peak_mb=135175 committed_delta_mb=131069 largest_vma_mb=131068]
alloc_counting/open_1_memory	ok [ms=1782 rss_mb=4105 peak_rss_mb=4105 vm_size_mb=4106 vm_peak_mb=8202 committed_delta_mb=4095 opened=1]
alloc_counting/open_2_memory	ok [ms=3523 rss_mb=8201 peak_rss_mb=8201 vm_size_mb=8202 vm_peak_mb=12298 committed_delta_mb=8191 opened=2]
alloc_counting/cycle_10_file	ok sum=10 [ms=20408 rss_mb=9 peak_rss_mb=4105 vm_size_mb=10 vm_peak_mb=8202 committed_delta_mb=0 ]
alloc_counting/cycle_10_memory	ok sum=10 [ms=20478 rss_mb=9 peak_rss_mb=4105 vm_size_mb=10 vm_peak_mb=8202 committed_delta_mb=0 ]
perturb/open_1_memory	ok [ms=7275 rss_mb=4105 peak_rss_mb=8200 vm_size_mb=4106 vm_peak_mb=8202 committed_delta_mb=3603 opened=1]
perturb/cycle_3_memory	ok sum=3 [ms=18695 rss_mb=9 peak_rss_mb=8201 vm_size_mb=10 vm_peak_mb=8202 committed_delta_mb=-396 ]
mlockall_unlimited/open_1_memory	ok [ms=4446 rss_mb=4106 peak_rss_mb=8202 vm_size_mb=4106 vm_peak_mb=8202 committed_delta_mb=3990 opened=1]
mlockall_limit_1G/open_1_memory	ok [ms=307 rss_mb=266 peak_rss_mb=522 vm_size_mb=266 vm_peak_mb=522 committed_delta_mb=256 opened=1]
overcommit_2/open_1_memory	ok [ms=0 rss_mb=7 peak_rss_mb=7 vm_size_mb=4106 vm_peak_mb=8202 committed_delta_mb=4095 opened=1]
overcommit_2/open_3_memory	ok [ms=1 rss_mb=7 peak_rss_mb=7 vm_size_mb=10250 vm_peak_mb=12298 committed_delta_mb=10239 opened=3]
overcommit_2/open_8_memory	ok [ms=3 rss_mb=10 peak_rss_mb=10 vm_size_mb=13066 vm_peak_mb=13322 committed_delta_mb=13056 opened=8]
overcommit_2/spawn_with_3	command=ok command_uid=error 12 fork=error 12 [ms=2 rss_mb=7 peak_rss_mb=7 vm_size_mb=10250 vm_peak_mb=12298 committed_delta_mb=10239 largest_vma_mb=10239]
overcommit_2/neighbor_6GB_beside_3	neighbor refused [ms=3 rss_mb=9 peak_rss_mb=9 vm_size_mb=10250 vm_peak_mb=12298 committed_delta_mb=10241 ]
thp_always/rss_per_connection_500	ok opened=500 [ms=195 rss_mb=1957 peak_rss_mb=1957 vm_size_mb=2047969 vm_peak_mb=2052064 committed_delta_mb=2047958 per_conn_kb=4002]
```

## Why a user would hit this

A server that holds several databases open (one per tenant, or several in-memory ones) and starts a child with `pre_exec` or `uid`, or calls `fork`, gets `ENOMEM`. With `transparent_hugepage=always`, each idle in-memory database keeps about 4 MB resident instead of 32 kB. A program that counts its allocations with its own global allocator (without `alloc_zeroed`), runs with `MALLOC_PERTURB_` set, or calls `mlockall`, pays gigabytes of resident memory and seconds for each connection. Under strict overcommit, idle connections use up the commit limit of other processes.

## Suspected area

By the code, not run: `crates/ox-sqlite/src/crt/mod.rs`, `library_memory()` picks up to `MEM_MAX` (about 4 GiB) for each instance and `Core::new` allocates it with `vec![0u8; ...]`. That costs nothing only while the allocator gets untouched zero pages from the system and the system does not count the reservation.
