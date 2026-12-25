# Oracle strength report

- Check 1, pull request #17 (`checks/oracle-strength/`)
- SQLite `3.55.0` (`c63252be05c68d554991a6c822b67595ea358916` source id of 2026-12-07)
- First stage: run 50928418241, `ox-sqlite` `7270d7829314f3c6538fd045f44c4b5334111798` (suite, fuzzcheck corpus, sqllogictest)
- Second stage: run 50974374515, `ox-sqlite` `777673838b67f50f1b4526739cd6e19484f79033` (TCL suite, realistic, Rust-specific, faults and scale; new scenarios). The translated engine (`crates/ox-sqlite/src/engine/`) is the same in both commits; the runtime and the API wrappers differ.

## Result

129 bugs were planted, one at a time, in a scratch copy of `ox-sqlite`. The test sets that existed before this check caught **112 (87%)**. 16 got past all of them and 1 was not tried against every set. Four areas were below 80%: FTS5 (#24), R-Tree (#25), printf (#22), numeric parsing and casts (#23). They were measured again, see below.

With the scenarios this check adds, each of the 17 is caught. That says the suite can now see these bugs, not that it would see other ones: each scenario was written for its bug.

**What runs on every change is much weaker than 87%.** Only the standard suite (and now `checks/wal-recovery`, nightly) runs on every change and every night; the other sets run only when their check is run again. Before this check the standard suite caught 32 of 129 (25%). With the new scenarios it catches 107, and 111 with the nightly crash recovery. The other 18 are caught only by the fuzzcheck corpus or sqllogictest. Whether the larger sets should also run before a release is a decision for the product owner.

## Second measurement: the four areas that were below 80%

- Pull request #58, run 51763829400, `ox-sqlite` `e1f47d99e1fa25613e1d73a9a0e873626b8e27c7` (oxlift 0.2.27)

32 broad scenarios were written for the four areas (`corpus/kept/`: `printf_*`, `numeric_*`, `fts5_*`, `rtree_*`), and 64 more bugs were planted in them. The writers of the scenarios saw no planted bug, and those who planted the bugs saw no scenario. **The standard suite alone, which runs on every change, now catches 80 of these areas' 84 bugs (95%)**, and at least 89% in each area. The scenarios in `corpus/mutants/`, which were written for single bugs, were left out of this measurement.

| area | first measurement, all sets | new bugs, standard suite | old and new, standard suite | not caught |
|---|---:|---:|---:|---|
| printf | 4 of 8 (50%) | 16 of 16 | 22 of 24 (92%) | 4005, 4007 |
| numeric parsing and casts | 6 of 8 (75%) | 16 of 16 | 24 of 24 (100%) | |
| FTS5 | 0 of 2 (0%) | 14 of 16 | 16 of 18 (89%) | 6312, 6315 |
| R-Tree | 0 of 2 (0%) | 16 of 16 | 18 of 18 (100%) | |

70 of the 80 were caught first by a new scenario, 10 by a file that the suite had already.

What still gets past the standard suite:

- 6312 (`fts5MergeRowidLists`): a prefix query over several tokens in a `detail=none` table returns negative rowids after the positive ones.
- 6315 (`fts5IndexMergeLevel`): a merge drops the delete marker of a row that an older level still holds, so the deleted row is found again.
- 4005 and 4007 (printf): the suite never executes their lines.

Each of the four has a scenario of its own in `corpus/mutants/`, which runs with the suite and catches it (6312 and 6315: run 51779326090). As before, that says that these bugs are seen, not that others like them would be.

The figures of the other areas below are from the first measurement and an older version of ox-sqlite.

# First measurement in detail

## By test set

Sets run in order and a bug counts for the first that catches it, so a later set is credited only with what the earlier ones missed.

| test set | caught first here |
|---|---:|
| regression suite and smoke corpus | 32 |
| fuzzcheck corpus (2b) | 6 |
| sqllogictest (2a) | 12 |
| TCL suite (2c) | 62 |
| realistic attack (7) | 0 |
| Rust-specific (4) | 0 |
| faults and scale (5) | 0 |

## By area

| area | planted | standard suite | suite, fuzzcheck, sqllogictest | all earlier sets | with the new scenarios |
|---|---:|---:|---:|---:|---:|
| FTS5 | 2 | 0 | 0 | 0 (0%) | 2 |
| R-Tree | 2 | 0 | 0 | 0 (0%) | 2 |
| printf | 8 | 3 | 3 | 4 (50%) | 8 |
| numeric parsing and casts | 8 | 1 | 2 | 6 (75%) | 8 |
| expression evaluator | 13 | 1 | 6 | 11 (84%) | 13 |
| query planner | 7 | 0 | 1 | 6 (85%) | 7 |
| dates | 9 | 5 | 5 | 8 (88%) | 9 |
| WAL | 13 | 0 | 0 | 12 (92%) | 13 |
| pager | 13 | 7 | 8 | 12 (92%) | 13 |
| record and varint | 13 | 3 | 5 | 12 (92%) | 13 |
| ALTER TABLE | 2 | 0 | 0 | 2 (100%) | 2 |
| B-tree | 13 | 6 | 9 | 13 (100%) | 13 |
| JSON | 6 | 2 | 2 | 6 (100%) | 6 |
| UPSERT | 2 | 0 | 1 | 2 (100%) | 2 |
| VDBE | 13 | 3 | 6 | 13 (100%) | 13 |
| foreign keys | 3 | 0 | 1 | 3 (100%) | 3 |
| triggers | 2 | 1 | 1 | 2 (100%) | 2 |

## Bugs the earlier sets did not catch

| id | area | function | kind of change | what a user would see | state |
|---|---|---|---|---|---|
| 1026 | pager | `sqlite3RunVacuum` | constant | VACUUM and VACUUM INTO lose PRAGMA application_id | survived |
| 2010 | WAL | `sqlite3PagerSavepoint` | relop | ROLLBACK of a WAL transaction that spilled pages leaves the last spilled page with rolled-back content in the cache | survived |
| 2024 | record and varint | `rtrimCollFunc` | off-by-one | COLLATE RTRIM treats a left string such as 'a ' as empty | survived |
| 3020 | expression evaluator | `patternCompare` | relop | GLOB character range excludes its upper bound | survived |
| 3024 | expression evaluator | `sqlite3CodeSubselect` | relop | a scalar subquery written with LIMIT 2 returns the second row | survived |
| 4002 | printf | `sqlite3_str_vappendf` | constant | `%g switches to exponent form one decade late: REAL 1e-05 renders as 0.00001 instead of 1.0e-05` | survived |
| 4006 | printf | `sqlite3StrAccumEnlarge` | relop | a built string that exactly fits the length limit fails with "string or blob too big" | partly tried |
| 4007 | printf | `sqlite3StrAccumEnlarge` | dropped-plus-one | truncating sqlite3_snprintf/vsnprintf keeps one byte too many and writes the NUL past the buffer | survived |
| 4008 | printf | `sqlite3_result_str` | removed-update | `an empty formatted result is NULL instead of '': typeof(printf('%s',''))` | survived |
| 4009 | numeric parsing and casts | `sqlite3Atoi64` | off-by-one | 19-digit overflow check skips the 18th digit: CAST('9223372036854775810' AS INTEGER) and such literals are misread | survived |
| 4010 | numeric parsing and casts | `sqlite3AtoF` | removed-update | REAL parsed from 21 or more digits is off by powers of ten: CAST('123456789012345678901234' AS REAL) | survived |
| 4021 | dates | `parseHhMmSs` | relop | the invalid time 24:01 is accepted: time('24:01') is not NULL | survived |
| 5010 | query planner | `exprAnalyze` | mask | `Indexed 'x<=A OR x=A' is merged into x>=A, losing the rows below A` | survived |
| 5023 | FTS5 | `fts5HighlightCb` | relop | highlight() merges two adjacent separate phrase hits instead of closing and reopening the marker | survived |
| 5024 | FTS5 | `fts5CursorFirst` | relop | `MATCH with rowid<=N returns nothing when the first match is exactly N` | survived |
| 5025 | R-Tree | `rtreeStepToLeaf` | relop | `RTREE query with coordinate <= value misses rows equal to the value` | survived |
| 5026 | R-Tree | `rtreeUpdate` | constant | Negative inexact upper bounds are rounded down instead of up, so stored RTREE boxes shrink and boundary queries miss rows | survived |

## Method

- The bugs are planted by hand (`checks/oracle-strength/mutants.json`; `cargo mutants` was not used): changed comparisons, constants, off-by-one, dropped updates and masks, spread over the areas the check names and a few more. All are compiled into one build and switched on one at a time by an environment variable (`mutate.py`).
- A bug counts as caught only when a set reports something it did not report in two runs without a bug, the changed line ran in that run, and a second run reports it again.
- The slowdown rule was off: timing noise on a shared runner would count as a catch.
- A set is not repeated for a bug whose line its clean runs never execute. For the TCL suite this is decided per test file, and at most 600 s of test time were run for one bug; seven bugs reached that limit and only 4006 was not caught by then.
- In the first measurement FTS5 and R-Tree have two planted bugs each, so their percentages are weak evidence. The areas are only as representative as the hand that chose the bugs.
- New scenarios: `corpus/mutants/` and, for crash recovery (m2001, m2005, m2006, m2009), `checks/wal-recovery/scenarios/`.
