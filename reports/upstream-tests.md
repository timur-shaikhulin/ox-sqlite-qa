# Upstream tests report

SQLite version: `3.55.0` (`2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`)
ox-sqlite commits: `5865f0065ec3c4c8fee5077eff09d8939f6bb705` (Check 2c), `1eb0dee64d9bbd10ba1ea47e102a6d7fd75f9768` (Check 2b), `4790f818395bc48b63a4f7e5d19ddfeeb62e020a` (Check 2a)

## 2a. sqllogictest

- Pull request: #8 (`checks/sqllogictest/run.sh`, in-process dual-engine `slt-diff`)
- CI run: https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/50819756440
- `ox-sqlite` commit: `4790f818395bc48b63a4f7e5d19ddfeeb62e020a`
- `sqllogictest` corpus commit: `c93ac416f05635ff5cc490009add936d9753d01d`
- Runtime: `138.0s` (`budget_stopped=false`, `parse_skips=0`)

| Group | Files | Statements | Queries | SAME | STMT_DIFF | QUERY_DIFF | ORDER_DIFF | PANIC | INTEGRITY_DIFF | CROSS_DIFF | orig_exp_fail | ox_exp_fail |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `select` (`select1..5.test`) | 5/5 | 1,822 | 8,884 | 10,706 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| `evidence` (`evidence/*.test`) | 12/12 | 171 | 318 | 489 | 0 | 0 | 0 | 0 | 0 | 0 | 3 | 3 |
| `index` (`index/**/*.test`) | 214/214 | 204,101 | 1,854,206 | 2,058,307 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| `random` (`random/**/*.test`) | 391/391 | 4,692 | 3,865,685 | 3,870,377 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| **Total** | **622/622** | **210,786** | **5,729,093** | **5,939,879** | **0** | **0** | **0** | **0** | **0** | **0** | **3** | **3** |

### Notes

- Both engines agreed identically on all 5,939,879 statements and queries (exact error codes/messages, raw storage classes/values, `slt` formatted output, and MD5 digests).
- The 3 `orig_exp_fail=3 / ox_exp_fail=3` entries in `evidence/` reflect identical behavior between SQLite `3.55.0` and `ox-sqlite` against the older upstream `sqllogictest` baseline, not an `ox-sqlite` divergence.
- End-of-file `PRAGMA integrity_check` ran on all 622 databases, and bidirectional read-only cross-engine DB checks ran on all 17 `select*` and `evidence/` databases (`0` differences).

## 2b. fuzzcheck corpus

- Pull request: #6 (`checks/fuzzcheck-corpus/run.sh`)
- CI run: https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/50803267161
- Engines tested: original SQLite `3.55.0`, release `ox-sqlite`, and `-C overflow-checks=on -C debug-assertions=on` `ox-sqlite` (via shared `ci/qa-shell`).

| Group | Extracted | SAME | DIFF | PANIC | HANG | FLAKY | ORIG_TIMEOUT |
|---|---:|---:|---:|---:|---:|---:|---:|
| `fuzz_db` (`fuzzdata3/7` + `dbfuzz2-seed1.db`) | 249 | 245 | 0 | 0 | 0 | 4 | 0 |
| `fuzz_sql` (filtered `fuzzdata1..8` `xsql`) | 302 | 302 | 0 | 0 | 0 | 0 | 0 |
| `synth_db` (deterministic bit-flipped/truncated DB mutants) | 300 | 300 | 0 | 0 | 0 | 0 | 0 |
| **Total** | **851** | **847** | **0** | **0** | **0** | **4** | **0** |

### Hypotheses & notes

- **Embedded-NUL harness mismatch (resolved in #7):** An earlier run (`50751638175`) reported 4 `DIFF`s (3 distinct signatures) on `fuzz_sql`. All 3 inputs contained embedded `\0` bytes and were caused by `ci/qa-shell`'s `Engine::complete()` diverging between `orig` (`CString::new` returning `false`) and `ox` (scanning up to the first `\0`). After aligning both backends in #7, `fuzz_sql` returned `302/302 SAME` with `0` findings.
- **Corrupted-DB & checked-overflow parity:** Across 245 deterministic `fuzzdata` malformed DBs, 302 `fuzzdata` SQL scripts, and 300 synthetic corrupted DB mutants, neither release nor `-C overflow-checks=on -C debug-assertions=on` `ox-sqlite` produced any `DIFF`, `PANIC`, or `HANG`.
- **Follow-up gap to refine later:** The 4 `FLAKY` `fuzz_db` entries disagreed across two runs of original SQLite itself (likely nondeterministic metadata/pointer or timing behavior in malformed DBs); future iterations can run the full `fuzzdata*.db` corpus (not just the 249/302 sample) and isolate why those 4 differed in original SQLite.

## 2c. TCL suite

- Pull request: #12 (`checks/tcl-suite/run.sh`, dual-engine public-interface Tcl driver `public_tester.tcl` + `qa-tcl-worker`)
- CI run: https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/50878182732
- `ox-sqlite` commit: `5865f0065ec3c4c8fee5077eff09d8939f6bb705`
- Runtime: `345.7s` (`discovered=1211`, `processed=1211`, `budget_stopped=false`, `PER_FILE_TIMEOUT=75s`, 4 workers)

| Verdict | Files | `orig` cases | `ox` cases | Notes |
|---|---:|---:|---:|---|
| `SAME` | 851 | 331,347 | 331,347 | Identical per-case `PASS`/`FAIL`/`ERR` outputs and top-level statuses (after filtering 117 nondeterministic `orig` items via `orig` re-run) |
| `DIFF` | 6 | 19,764 | 19,496 | 1 new confirmed bug (`ox-sqlite#17`), 4 known `>~55 MiB` OOM reproductions (`ox-sqlite#15`), 1 75s soak timeout cutoff (`fuzz.test`, 19,401/19,401 shared cases `SAME`) |
| `PANIC` | 0 | 0 | 0 | 0 panics across all 857 executed `.test` files |
| `HANG` | 0 | 0 | 0 | 0 `ox`-only timeouts |
| `SKIP_TESTFIXTURE` | 282 | 0 | 0 | Require `-DSQLITE_TEST` / internal `src/test*.c` commands (cataloged in `qa-gap` #14) |
| `SKIP_ORIG_NO_CASES` | 44 | 0 | 0 | 0 cases emitted on `orig` under build options / Linux x64 (`icu`, `shared_cache`, `rbu`, `memdebug`, `debug`, Windows, or `test_syscall` guards) |
| `SKIP_META` | 20 | 0 | 0 | Meta-runners (`all`, `veryquick`, `quick`, `full`, `permutations`, `releasetest`, `soak`, `speed*`, `threadtest*`, and `writecrash.test` loop without `crash_on_write`) |
| `SKIP_ORIG_TOPERR` | 8 | 0 | 0 | Top-level `testfixture`-only options/helpers that fail before first case on `orig` too (`-has-codec` in 4 files, `md5sum`, `::DB`, etc.) |
| **Total** | **1,211** | **351,111** | **350,843** | **857 files executed through public API; 354 skipped** |

### Triage of all 6 `DIFF` files

1. **`mmap3.test` (`mmap3-1.2`, `mmap3-1.3`) — New bug filed as `ox-sqlite#17` (`likelihood:medium`, `wrong-result`):**
   - Setting `PRAGMA mmap_size = N;` succeeds initially on both engines, but after the first write/map of a file-backed database (`CREATE TABLE t(a INT);`), `PRAGMA mmap_size;` still returns `N` on original SQLite `3.55.0` (and ASan+UBSan `ORIG_SQLITE3_SAN`, exit `0`) whereas `ox-sqlite` returns `0` (`unixRemapfile` resets `pFd->mmapSizeMax = 0` when `osMmap` fails on file-backed `MAP_SHARED` mappings).
   - Minimized to 3 lines in `regressions/17.sql` and confirmed twice in CI via `file-issue.yml` (run `50883383274`).
2. **`bigsort.test` (`1.1`), `triggerC.test` (`1.12`), `vacuum6.test` (`4.1.3.2`), `view3.test` (`1.1`) — Known open `ox-sqlite#15` (`likelihood:high`, `error-differs`):**
   - All 4 fail with `out of memory` (`SQLITE_NOMEM`) on `ox-sqlite` while passing on original SQLite `3.55.0` due to the single-call `>~55 MiB` heap ceiling (e.g. `vacuum6-4.1.3.2` `VACUUM` on an 18 MB indexed table at `page_size=65536`; `triggerC-1.12` recursive `AFTER UPDATE` trigger before reaching `SQLITE_MAX_TRIGGER_DEPTH=1000`; `view3-1.1` 16-level binary `UNION` view expansion; `bigsort-1.1` `CREATE INDEX` with `PRAGMA cache_size = 4194304`). Documented on `ox-sqlite#15`.
3. **`fuzz.test` — 75s per-file soak timeout cutoff (not an engine divergence):**
   - Both `orig` (`19,669` cases) and `ox` (`19,401` cases) hit the 75s per-file timeout during the 35,000-case random SQL parser soak loop; all `19,401` shared cases matched identically (`0` mismatches).

### Parts that could not run (`qa-gap` #14)

- Upstream `testfixture` links ~45 `src/test*.c` modules compiled with `-DSQLITE_TEST` that reach directly into internal C globals, structs, and raw `sqlite3*` pointers not exported by `ox-sqlite`'s safe Rust API.
- Opened #14 (`qa-gap`) cataloging the missing `-DSQLITE_TEST` / C-symbol export build step and the empirical breakdown of all `282` `SKIP_TESTFIXTURE` files (`load_static_extension` 30, `sqlite3_fts3_may_be_corrupt` 29, `sqlite3_shutdown` 21, `sqlite3_connection_pointer` 20, `register_tcl_module` 19, `sqlite3_enable_shared_cache` 18, `sqlite3_db_config` 15, `testvfs` 15, `run_thread_tests` 12, `save_prng_state` 11, etc.).
