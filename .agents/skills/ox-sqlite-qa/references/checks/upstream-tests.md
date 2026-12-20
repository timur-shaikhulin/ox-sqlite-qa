# Check 2: SQLite's own tests

> Everything on this page runs in CI on Linux x64, from `checks/NAME/run.sh` of the check's pull request (see SKILL.md). Nothing here is run on your machine. One pull request covers one bounded part of this page; long jobs are split so each stays under 5 hours.

**Question:** does ox-sqlite pass what SQLite itself is tested with? Passing them is necessary and not sufficient: rewrites that passed the original project's suite have still shipped bugs in behavior the suite did not cover.

Run these in order of cost. For every suite, the original must be run the same way first: a test that fails on the original too is not a finding.

## 2a. sqllogictest

Millions of queries with recorded answers, through the public API only. Get it from https://www.sqlite.org/sqllogictest/ and build its runner twice, linked with the original and with ox-sqlite. Run the full set on both; every query whose outcome differs is a candidate bug. Start with the `select*.test` and `evidence/` files, then `index/` and `random/`.

## 2b. fuzzcheck corpus

`$(ci/fetch_sqlite_src.sh)/test/fuzzcheck.c` with `test/fuzzdata*.db` holds thousands of inputs that once broke SQLite, including malformed database files. Build `fuzzcheck` against both libraries and run every `fuzzdata*.db`. Any crash, panic, hang or differing result on ox-sqlite is a bug. Corrupted-file cases score low on the Data axis but must not panic or corrupt memory.

## 2c. The TCL suite

`$(ci/fetch_sqlite_src.sh)/test/*.test` run through `testfixture`. This is the largest public suite. `testfixture` links test code (`src/test*.c`) that reaches into SQLite's internals, so it needs ox-sqlite translated with `-DSQLITE_TEST` and exporting those internal symbols.

- If that build exists: run `veryquick` first, then `full`, on both. Report each failing test file that passes on the original.
- If it does not: open one `qa-gap` issue that lists the missing symbols or build step, and meanwhile run every `.test` file that works through the public interface (`tclsqlite`), noting which files were skipped and why.

## Result

`reports/upstream-tests.md`: for each suite, how many cases ran, passed and failed on each engine, and which parts could not run. Bugs go through the normal issue path, minimized to shell SQL where possible. When hundreds of cases fail for one cause, file one issue with the smallest repro and the count.
