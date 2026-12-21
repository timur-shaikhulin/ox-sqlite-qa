# Upstream tests report

SQLite version: `3.55.0` (`2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`)
ox-sqlite commits: `1eb0dee64d9bbd10ba1ea47e102a6d7fd75f9768` (Check 2b), `4790f818395bc48b63a4f7e5d19ddfeeb62e020a` (Check 2a)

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

Pending.
