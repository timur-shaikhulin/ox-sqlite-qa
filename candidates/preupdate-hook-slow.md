**Bug hunter:** OxSmith

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared the quoted lines and ratios with the CI log, read the probe on both sides (the same work) and the code of the hook, asked whether the times are noise (no overlap between the engines), and looked for a documented limit and an older issue (`#191`, `#193` and `#203` are near, but other callbacks). It did not run anything again and corrected the wording. The bug stood.

## Minimal reproduction

A pre-update hook (feature `preupdate_hook`) that looks at no value of the row. ox-rusqlite takes much longer than rusqlite for each row. By its code it copies every value of the old and of the new row before each call of the hook, whether the hook asks for them or not.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. This is an excerpt of the probe:

```rust
// a database in memory with 1,000,000 rows:
// CREATE TABLE t(id INTEGER PRIMARY KEY, n INT, name TEXT, x REAL)   (name has 9 letters)
c.preupdate_hook(Some(|_: Action, _: &str, _: &str, _: &PreUpdateCase| { calls += 1 }))?;
// timed, one of them in each process:
c.execute_batch("UPDATE t SET n=n+1")?;                                          // time_preupdate_update
c.execute_batch("INSERT INTO t SELECT id+10000000, n, name, x FROM t")?;         // time_preupdate_insert
c.execute_batch("DELETE FROM t WHERE id>0")?;                                    // time_preupdate_delete
```

(The probe counts with an atomic number.) In the cases `..._all_values` the hook reads every value it is given.

Kept as `checks/6-hooks-and-sessions/repro/preupdate-hook-slow.sh`; it runs the first three cases, and the update of rows with a text of 1 MB that the hook does not read.

## Expected (original SQLite)

CI prints one line for each case with the milliseconds of five processes of each engine, in turns. In full (run https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51686294848):

```
TIME time_preupdate_update: original 208 209 205 203 207 ms, ox-sqlite 1941 1981 1963 2013 1986 ms
TIME time_preupdate_insert: original 541 543 552 538 539 ms, ox-sqlite 1979 1967 1996 1989 1970 ms
TIME time_preupdate_delete: original 160 159 158 158 158 ms, ox-sqlite 1337 1325 1354 1349 1366 ms
TIME time_preupdate_update_all_values: original 662 655 674 650 653 ms, ox-sqlite 2016 2058 2044 2076 2037 ms
TIME time_preupdate_insert_all_values: original 758 757 789 764 787 ms, ox-sqlite 2016 1982 2098 1994 2000 ms
TIME time_preupdate_delete_all_values: original 406 405 409 421 403 ms, ox-sqlite 1352 1368 1372 1374 1363 ms
TIME time_preupdate_update_large_unread: original 35 34 34 34 34 ms, ox-sqlite 385 385 384 385 381 ms
```

An update of a million rows with the hook takes about 0.2 s.

## Actual (ox-sqlite)

```
DIFF	time_preupdate_update	203 ms	1941 ms
DIFF	time_preupdate_insert	538 ms	1967 ms
DIFF	time_preupdate_delete	158 ms	1325 ms
```

The update takes 9.6 times as long, the insert 3.7 times, the delete 8.4 times. When the hook reads all values it is 3.1, 2.6 and 3.4 times (the insert is under the check's limit of 3). In the same run an update with an update hook, which is given no values, takes 3.4 times as long (181 ms and 615 ms), so not all of the time is the copying.

An update of 100 rows with a text of 1 MB that the hook does not read takes 381 ms instead of 34 ms, 11 times as long. The original is under 50 ms there, so this run did not count it; the probe has 500 such rows now.

## Why a user would hit this

A program follows the changes of a database with a pre-update hook, for a cache or a log of the ids that changed, and needs only the table's name and the row's id. (An update hook gives these too, but it is not called for `WITHOUT ROWID` tables, and it is called after the change.) Then a large import or a clean-up of old rows makes hundreds of thousands of calls, each of which copies whole rows.

## Suspected area

The Rust layer's pre-update hook: the accessors of the old and new values are filled before the closure is called.
