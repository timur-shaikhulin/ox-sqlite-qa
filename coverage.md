# Coverage

One line per merged check: date, pull request, check, volume run in CI, issues opened or commented on. Also the last examined commits of ox-sqlite and SQLite (for check 6).

- 2026-12-21 | #1 | Check 0 (CI builds both engines) | 1 smoke scenario (`corpus/kept/smoke.sql`) + cross-check: 1 SAME, 0 DIFF, 0 XDIFF, 0 FLAKY, 0 ERROR (run 50739487822) | none found | ox-sqlite `0fb185cddfbc4587a6f58004b3c0e18ad8235fa9`, SQLite `3.55.0` (`c63252be05c68d554991a6c822b67595ea358916`)
- 2026-12-21 | #3 | Check 4 (Rust-specific) | 14 SQL suites (release + overflow-checked), 13 TZ formats, 12 limits, 8 FS/URI/VFS, 12 `ox-rusqlite` probes (run 50747126583) | #4 (`likelihood:high`) | ox-sqlite `1eb0dee64d9bbd10ba1ea47e102a6d7fd75f9768`, SQLite `3.55.0` (`c63252be05c68d554991a6c822b67595ea358916`)
- 2026-12-21 | #6 | Check 2b (fuzzcheck corpus) | 249 `fuzz_db` (245 SAME, 4 flaky on orig), 302 `fuzz_sql` (302 SAME), 300 `synth_db` (300 SAME) across release + overflow-checked builds: 0 DIFF/PANIC/HANG (run 50803267161) | none found | ox-sqlite `1eb0dee64d9bbd10ba1ea47e102a6d7fd75f9768`, SQLite `3.55.0` (`c63252be05c68d554991a6c822b67595ea358916`)
- 2026-12-21 | #8 | Check 2a (sqllogictest) | 622/622 upstream .test files (210,786 stmts, 5,729,093 queries, 17 cross-checked DBs): 5,939,879 SAME, 0 DIFF/ORDER_DIFF/PANIC/INTEGRITY_DIFF/CROSS_DIFF (run 50819756440) | none found | ox-sqlite `4790f818395bc48b63a4f7e5d19ddfeeb62e020a`, SQLite `3.55.0` (`c63252be05c68d554991a6c822b67595ea358916`)
- 2026-12-21 | #9 | Check 5 (faults and scale) | >1 GiB (1.19 GB), >2 GiB (2.27 GB), >4 GiB (4.41 GB) cross-check (12/12 SAME); 27/27 page-sizes/1000-col/deep-btree/80MB-VACUUM exact SHA-256 SAME; 72/72 OOM sweep SAME; 11/11 tmpfs ENOSPC + RLIMIT_FSIZE SAME; 23 hot-journal + 151 WAL/corrupt-WAL + 2 mmap SAME (run 50824547384) | none found | ox-sqlite `012d0830245c456a8e5a2360ef899294aa03347d`, SQLite `3.55.0` (`c63252be05c68d554991a6c822b67595ea358916`)

