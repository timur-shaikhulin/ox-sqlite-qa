# Upstream tests report

SQLite version: `3.55.0` (`2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`)
ox-sqlite commit: `1eb0dee64d9bbd10ba1ea47e102a6d7fd75f9768`

## 2a. sqllogictest

Pending.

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
