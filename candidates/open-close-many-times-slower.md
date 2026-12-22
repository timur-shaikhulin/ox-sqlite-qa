**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `777673838b67f50f1b4526739cd6e19484f79033`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (checked that the original takes at least 50 ms, that ox-sqlite was slow again on the harness's rerun, the open flags of both sides, and that the documented speed limit (1.4 to 1.5 times in reports/STATUS.md) does not come near this)

## Minimal reproduction

```rust
fn main() -> ox_rusqlite::Result<()> {
    let start = std::time::Instant::now();
    for _ in 0..3000 {
        let db = ox_rusqlite::Connection::open_in_memory()?;
        db.execute_batch("PRAGMA synchronous=OFF; CREATE TABLE IF NOT EXISTS t(a)")?;
        let _: i64 = db.query_row("SELECT count(*)+1 FROM t", (), |r| r.get(0))?;
    }
    println!("{} ms", start.elapsed().as_millis());
    Ok(())
}
```

CI reruns it from `checks/6-variant-hunt/repro/open-close-many-times-slower.sh`.

## Expected (original SQLite)

```
default/cycle_3000_memory	ok sum=3000 [ms=104 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 ]
default/cycle_3000_file	ok sum=3000 [ms=160 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 ]
thp_always/cycle_3000_memory	ok sum=3000 [ms=104 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 ]
thp_madvise/cycle_3000_memory	ok sum=3000 [ms=102 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 ]
```

## Actual (ox-sqlite)

```
default/cycle_3000_memory	ok sum=3000 [ms=952 rss_mb=9 peak_rss_mb=9 vm_size_mb=10 vm_peak_mb=8202 committed_delta_mb=0 ]
default/cycle_3000_file	ok sum=3000 [ms=1080 rss_mb=9 peak_rss_mb=9 vm_size_mb=10 vm_peak_mb=8202 committed_delta_mb=0 ]
thp_always/cycle_3000_memory	ok sum=3000 [ms=890 rss_mb=9 peak_rss_mb=11 vm_size_mb=10 vm_peak_mb=8202 committed_delta_mb=0 ]
thp_madvise/cycle_3000_memory	ok sum=3000 [ms=922 rss_mb=9 peak_rss_mb=9 vm_size_mb=10 vm_peak_mb=8202 committed_delta_mb=0 ]
```

## Why a user would hit this

Programs and test suites that open a connection for each request, job or test pay the extra cost on every one of them.

## Suspected area

By the code, not run: every `Library` is a new instance with its own memory (`library_memory()`, `Core::new` in `crates/ox-sqlite/src/crt/mod.rs`) and its own initialisation of SQLite. Which part costs the time was not measured.
