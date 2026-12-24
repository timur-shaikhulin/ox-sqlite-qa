# QA plan for ox-sqlite

The agent works through this list from the top. Each check is done as one or more pull requests; all of it runs in CI on Linux x64 and nowhere else. A pull request is merged only when its goal is reached, every finding is filed as an issue, and the merge gate is green. The product owner may reorder rows or set a status by hand.

Status values: `todo`, `in progress #PR`, `done`, `blocked #N` (N is the `qa-gap` issue), `continuous` (never finishes; taken when nothing above it is open).

| # | Check | Page | Status | Last run | Result |
|---|---|---|---|---|---|
| 0 | CI builds both shells from the same SQLite version and the suite is green (`ci/versions.env`, `ci/sqlite-flags.txt`) | README, "CI setup" | done | 2026-12-21 | Shared `ci/qa-shell` driver built against SQLite 3.55.0 (`orig`) and `ox-sqlite` safe Rust API (`0fb185cddf`, `ox`); `corpus/kept/smoke.sql` `SAME` with cross-check `SAME` (run 50739487822) |
| 1 | Oracle strength: plant 100+ bugs, count how many the tests catch | oracle-strength.md | done | 2026-12-22 | 129 planted bugs: the earlier test sets caught 112 (87%); below 80% in FTS5, R-Tree, printf and numeric parsing (qa-gap #22 to #25); 79 new scenarios, each catching its bug (runs 50928418241, 50974374515) |
| 2a | SQLite's tests: sqllogictest | upstream-tests.md | done | 2026-12-21 | 622/622 files (210,786 stmts + 5,729,093 queries = 5,939,879 ops): 0 DIFF/ORDER_DIFF/PANIC/INTEGRITY_DIFF/CROSS_DIFF; `orig_exp_fail=3 / ox_exp_fail=3` in `evidence/` (run 50819756440) |
| 2b | SQLite's tests: fuzzcheck corpus | upstream-tests.md | done | 2026-12-21 | 245/249 `fuzz_db` SAME (4 flaky on orig), 302/302 `fuzz_sql` SAME, 300/300 `synth_db` SAME; 0 DIFF/PANIC/HANG across release and overflow-checked builds (run 50803267161) |
| 2c | SQLite's tests: TCL suite | upstream-tests.md | done | 2026-12-21 | 1,211 files processed (857 executed, 351,111 orig / 350,843 ox cases; 354 skipped, `qa-gap` #14): 851 SAME, 0 PANIC/HANG, filed `ox-sqlite#17` (`likelihood:medium`, `wrong-result`: `PRAGMA mmap_size` resets to 0), 4 OOM repros commented on `ox-sqlite#15` (`bigsort`/`triggerC`/`vacuum6`/`view3`), 1 75s soak cutoff (`fuzz.test`, 19,401/19,401 shared SAME) (run 50878182732) |
| 4 | Rust-specific: panics, integer and text semantics, Miri and sanitizers | rust-specific.md | done | 2026-12-21 | 14/14 overflow-checked+debug-assertions SAME, 13/13 TZ SAME, 8/8 FS SAME, 12/12 ox-rusqlite probes PASS; filed #4 (`likelihood:high`, single-call >~55 MiB `SQLITE_NOMEM`) (run 50747126583) |
| 7 | Realistic attack: rusqlite, sqlx, Diesel, SeaORM, real database files | realistic-attack.md | done | 2026-12-21 | `api-diff` 17/17 non-OOM `SAME` (utf16, callbacks/hooks/preupdate/window/re-entrancy, 2MB blob I/O, serialize, session bytes, 377 math exprs), `ox-rusqlite` 6/6 non-OOM `PASS` (8-thread WAL, interrupt, cache churn, 9 types, 3 vtabs, hooks/backup/session), 3/3 SQL app suites `SAME`; filed #11 (`likelihood:high`, `panic`: null-write on 60 MiB / `hard_heap_limit64`) (run 50832139735) |
| 5 | Failures and scale: cross-check, past 1 GB, out of memory, I/O errors, crash | faults-and-scale.md | done | 2026-12-21 | >1G/>2G/>4G (4.41 GB) cross-check 12/12 SAME, 27/27 page-size/80MB-VACUUM exact SHA-256 SAME, 72/72 `hard_heap_limit64` OOM SAME, 11/11 `tmpfs` ENOSPC/`RLIMIT_FSIZE` SAME, 3+20 hot-journal & 1+150 corrupted-WAL & 2 mmap SAME; 0 findings (run 50824547384) |
| 6 | Variant hunt on every change of SQLite, the translator or the mappings | variant-hunt.md | continuous | 2026-12-23 | Third hunt over the code changed by oxlift 0.2.4 to 0.2.10, ox-sqlite `912a632`: filed `ox-sqlite#77` to `#99` (3 medium, 20 low), commented on `#28` and `#31`; probes and repros in `checks/6-variant-hunt-3/` (run 51271699503). Second hunt over the hand-written runtime and `ox-rusqlite`, ox-sqlite `3678198`: filed `ox-sqlite#47` to `#51` and `#53` to `#62` (1 high, 9 medium, 5 low), commented on `#26` and `#50`; probes and repros in `checks/6-variant-hunt-2/` (run 51033591173). First hunt, ox-sqlite `7776738`: `#26` to `#41` (1 high, 10 medium, 5 low) (run 50990670956) |
| 3 | Differential fuzzing | diff-fuzz.md | continuous | 2026-12-24 | Sixth full run with new seeds, ox-sqlite `65e28de` (oxlift 0.2.16): 118,587 cases, no new bug and no fixed bug came back (run 51471107873). Fifth full run, ox-sqlite `912a632` (oxlift 0.2.10): 141,985 cases, no new bug and no fixed bug came back; commented on `#31` (run 51266643450). Before: four full runs, 461,271 generated cases with 20.2 million statements, five sources: filed `ox-sqlite#65` (low), commented on `#26`, `#31` and `#65`; the other differences are open issues, known limitations or faults of the harness, now fixed. Catches 15 of 17 planted bugs the older tests missed. Fuzzer in `checks/3-diff-fuzz/`, next run with a new seed (runs 51031191591, 51072609077, 51109615330, 51144314728) |

## Release gate

Do not call a release ready while any of these is false:

- [ ] Check 1 was run on this version and every module's catch rate is 80% or more.
- [x] Checks 2a and 2b pass with no failure that the original does not have.
- [ ] No open issue labelled `likelihood:high`, and none labelled `crash`, `panic` or `file-differs` with `likelihood:medium`.
- [ ] The last CI run on `main` is green: every scenario in `regressions/` belongs to an open, known bug or is SAME.
- [ ] Every `blocked` row and every open `qa-gap` issue is listed in the release notes as not verified.
