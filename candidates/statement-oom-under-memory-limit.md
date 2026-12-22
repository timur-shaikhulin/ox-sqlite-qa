**Likelihood:** Feature 3 × Data 2 × Defaults 1 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `777673838b67f50f1b4526739cd6e19484f79033`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (checked that both engines had the same limit and the original succeeded twice, that the README limit about one call covers Windows and the 4 GiB maximum only, and that #15 (closed) was verified without a limit and #26 is about many sizes)

## Minimal reproduction

```rust
fn main() -> ox_rusqlite::Result<()> {
    let db = ox_rusqlite::Connection::open_in_memory()?;
    let n: i64 = db.query_row("SELECT length(randomblob(300000000))", (), |r| r.get(0))?;
    println!("{n}");
    Ok(())
}
```

```sh
ulimit -v 1048576 && ./target/release/repro
```

CI reruns it from `checks/6-variant-hunt/repro/statement-oom-under-memory-limit.sh`.

## Expected (original SQLite)

```
ulimit_v_1G/blob_300MB	ok len=300000000 [ms=876 rss_mb=4 peak_rss_mb=290 vm_size_mb=10 vm_peak_mb=296 committed_delta_mb=108 ]
ulimit_v_1G/rows_300MB	ok sum=300000000 [ms=219 rss_mb=312 peak_rss_mb=313 vm_size_mb=319 vm_peak_mb=320 committed_delta_mb=312 ]
ulimit_v_2G/blob_700MB	ok len=700000000 [ms=2037 rss_mb=4 peak_rss_mb=671 vm_size_mb=10 vm_peak_mb=678 committed_delta_mb=144 ]
ulimit_v_4G/blob_300MB_with_3_open	ok len=300000000 [ms=888 rss_mb=4 peak_rss_mb=290 vm_size_mb=10 vm_peak_mb=297 committed_delta_mb=64 ]
mlockall_limit_1G/blob_300MB	ok len=300000000 [ms=708 rss_mb=10 peak_rss_mb=296 vm_size_mb=10 vm_peak_mb=296 committed_delta_mb=40 ]
overcommit_2/blob_600MB_with_8_open	ok len=600000000 [ms=1749 rss_mb=4 peak_rss_mb=576 vm_size_mb=11 vm_peak_mb=583 committed_delta_mb=150 ]
```

## Actual (ox-sqlite)

```
ulimit_v_1G/blob_300MB	fail: select: out of memory [ms=0 rss_mb=6 peak_rss_mb=6 vm_size_mb=266 vm_peak_mb=522 committed_delta_mb=256 ]
ulimit_v_1G/rows_300MB	fail: insert: out of memory [ms=367 rss_mb=511 peak_rss_mb=511 vm_size_mb=523 vm_peak_mb=523 committed_delta_mb=525 ]
ulimit_v_2G/blob_700MB	fail: select: out of memory [ms=0 rss_mb=7 peak_rss_mb=7 vm_size_mb=266 vm_peak_mb=522 committed_delta_mb=257 ]
ulimit_v_4G/blob_300MB_with_3_open	fail: select: out of memory [ms=5 rss_mb=9 peak_rss_mb=9 vm_size_mb=2571 vm_peak_mb=3082 committed_delta_mb=2560 ]
mlockall_limit_1G/blob_300MB	fail: select: out of memory [ms=301 rss_mb=266 peak_rss_mb=522 vm_size_mb=266 vm_peak_mb=522 committed_delta_mb=265 ]
overcommit_2/blob_600MB_with_8_open	fail: select: out of memory [ms=3 rss_mb=11 peak_rss_mb=11 vm_size_mb=13322 vm_peak_mb=13578 committed_delta_mb=13312 ]
```

## Why a user would hit this

A service with `LimitAS=` / `ulimit -v`, or on a host with strict overcommit, that stores or builds a few hundred MB in one statement gets `SQLITE_NOMEM`, although the limit leaves enough room for SQLite to do it. Other open connections make it worse.

## Suspected area

By the code, not run: `crates/ox-sqlite/src/crt/mod.rs`, `library_memory()` gives the instance a smaller memory (256 MiB and less) when the system refuses a large reservation, and `Core::grown` can only enlarge it between calls. The symptom is that of #15 (closed, fixed for a process without a limit).
