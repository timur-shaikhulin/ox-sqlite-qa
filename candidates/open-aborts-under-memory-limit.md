**Likelihood:** Feature 3 × Data 3 × Defaults 1 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `777673838b67f50f1b4526739cd6e19484f79033`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (checked that both engines ran under the same limit and that the original gave the same result twice, the harness, the documented 4 GiB maximum, and #15, #16, #26)

## Minimal reproduction

```rust
use ox_rusqlite::Connection;

fn main() -> ox_rusqlite::Result<()> {
    let mut held = Vec::new();
    for i in 1..=2 {
        let db = Connection::open_in_memory()?;
        db.execute_batch("PRAGMA synchronous=OFF; CREATE TABLE IF NOT EXISTS t(a INTEGER PRIMARY KEY, b TEXT); INSERT OR REPLACE INTO t VALUES(1,'x')")?;
        held.push(db);
        eprintln!("progress {i}");
    }
    Ok(())
}
```

```sh
ulimit -v 131072 && ./target/release/repro
```

CI reruns it from `checks/6-variant-hunt/repro/open-aborts-under-memory-limit.sh`.

## Expected (original SQLite)

```
ulimit_v_128M/open_2_memory	ok [ms=0 rss_mb=4 peak_rss_mb=4 vm_size_mb=10 vm_peak_mb=10 committed_delta_mb=0 opened=2]
ulimit_v_1G/open_10_memory	ok [ms=1 rss_mb=4 peak_rss_mb=4 vm_size_mb=11 vm_peak_mb=11 committed_delta_mb=0 opened=10]
ulimit_v_4G/open_40_memory	ok [ms=4 rss_mb=5 peak_rss_mb=5 vm_size_mb=12 vm_peak_mb=12 committed_delta_mb=47 opened=40]
ulimit_v_16G/open_40_memory	ok [ms=9 rss_mb=5 peak_rss_mb=5 vm_size_mb=12 vm_peak_mb=12 committed_delta_mb=1 opened=40]
ulimit_v_4G/threads_8x50	ok sum=400 [ms=29 rss_mb=5 peak_rss_mb=5 vm_size_mb=538 vm_peak_mb=602 committed_delta_mb=88 ]
mlockall_limit_1G/open_20_memory	ok [ms=1 rss_mb=11 peak_rss_mb=11 vm_size_mb=11 vm_peak_mb=11 committed_delta_mb=0 opened=20]
overcommit_2/open_64_memory	ok [ms=4 rss_mb=6 peak_rss_mb=6 vm_size_mb=12 vm_peak_mb=12 committed_delta_mb=1 opened=64]
many@4194304	opened=40; exit=0
```

## Actual (ox-sqlite)

```
ulimit_v_128M/open_2_memory	died rc=-6 [last_progress=1 memory allocation of 67108864 bytes failed | note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace]
ulimit_v_1G/open_10_memory	died rc=-6 [last_progress=9 memory allocation of 67108864 bytes failed | note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace]
ulimit_v_4G/open_40_memory	died rc=-6 [last_progress=15 memory allocation of 67108864 bytes failed | note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace]
ulimit_v_16G/open_40_memory	died rc=-6 [last_progress=19 memory allocation of 67108864 bytes failed | note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace]
ulimit_v_4G/threads_8x50	died rc=-6 [last_progress=0 memory allocation of 268435456 bytes failed | note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace]
mlockall_limit_1G/open_20_memory	died rc=-6 [last_progress=9 memory allocation of 67108864 bytes failed | note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace]
overcommit_2/open_64_memory	died rc=-6 [last_progress=15 memory allocation of 67108864 bytes failed | note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace]
many@4194304	opened=15; exit=134 stderr: memory allocation of 67108864 bytes failed 
```

The same kind of row (the original opens everything, ox-sqlite dies with `rc=-6`) is also printed for `ulimit_v_128M/open_10_memory`, `ulimit_v_128M/open_40_memory`, `ulimit_v_128M/open_40_one_file`, `ulimit_v_128M/open_40_files`, `ulimit_v_1G/open_40_memory`, `ulimit_v_1G/open_40_files`, `ulimit_v_4G/open_40_files`, `ulimit_v_16G/open_40_files` and `overcommit_2/open_64_files`. In the threads case the size of the failed allocation differs between CI runs.

## Why a user would hit this

A service run with `ulimit -v` or systemd `LimitAS=`, or a host with strict overcommit (`vm.overcommit_memory=2`), dies with SIGABRT while opening a connection. The program gets no `Result` to handle, while SQLite opens all of the connections in the same setting.

## Suspected area

By the code, not run: `crates/ox-sqlite/src/crt/mod.rs`, `Core::new` allocates the instance's memory with `vec![0u8; ...]`, which aborts when the allocation fails, and `library_memory()` never goes below 64 MiB per instance. `library_memory()` also tests the room with a `try_reserve_exact` that it frees before the real allocation, so with several threads the room can be gone in between (the `threads_8x50` row).
