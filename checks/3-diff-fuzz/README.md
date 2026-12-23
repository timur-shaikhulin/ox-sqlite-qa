# Check 3: differential fuzzing

`run.sh` generates SQL from several sources, runs every case on both engines with the
skill's `diff_run.sh` (unchanged: stdout, stderr, exit code, every file's hash, time),
sorts the differences by cause and shrinks one case of each cause.

Then `strength.py` runs the same sources against mutants of check 1. In CI the work is split over
nine runners (`SHARDS`): one or two for each source, three for the mutants. On one machine it takes
about 3 hours (`plan.json` and `strength.json` hold the budgets). The result is not clean, and `run.sh`
exits non-zero, if a harness failure is listed: a source that fails to generate, runs no
case, is partly blind (its `fail_on` in `plan.json`), is mostly flaky or failing, or a case
the harness could not judge.

In the results: `summary.md` (failures first, then counts per source and the clusters),
`clusters.tsv`, `clusters/cNNN/` (the case, its reduced form, the difference), `samples/`,
`strength.tsv`, `strength-notes.md`, `strength-log.txt`.

## A source: `sources/NAME.py`

    python3 sources/NAME.py --seed N --count K --out DIR

* Writes K cases `DIR/NAME-N-00000.sql`, ... and nothing else outside DIR.
* A case that starts from a damaged or unusual database also has `CASE.base.sql` (run by the
  original shell to build `CASE.db`) and may have `CASE.patch` (lines `OFFSET HEXBYTES`,
  written over the file afterwards).
* The same seed gives the same bytes. Python 3 standard library only, never `sqlite3`.
* Environment in CI: `QA_ROOT` (this repository), `SQLITE_SRC` (upstream source tree),
  `ORIG_SQLITE3` (the original shell, for reading upstream corpora).
* The shell is `ci/qa-shell` run as `sqlite3 -batch test.db <case.sql`: only the dot commands
  that driver implements.

## What a case may contain

* One statement per line (the reducer drops lines).
* Deterministic: no `random()`, `randomblob()`, `'now'`, `current_*`; every query that can
  return more than one row is ordered by something that fixes the order completely.
* Relative file names only.
* Small: well under a second on the original.
* Statements may fail (error texts are compared too), but a source whose statements mostly
  fail tests little: aim for under 20% errors.

## Limits of a run

Each shell run gets 20 s, and no file it writes may grow over 256 MiB (the disk is small and
cases run in parallel). A write over the limit fails with an error, as on a full disk, and the
case goes on. The engine must not be killed there (SIGXFSZ): Linux then writes a core dump of
ox-sqlite's 4 GiB address space, which takes 10 s and looks like a slow statement.
A slow case, and one where only one engine reports a failed write, is run again alone with a
2 GiB file limit before it counts.

Memory: the original gets at most 6 GiB of address space, and of the cases that name a value of
1,000,000 bytes or more only two run at once. Without a limit `mutate` can turn a scenario of 2.5 GB
into one of 250 GB. ox-sqlite never uses more than 4 GiB and must not get such a limit: with less
than 8 GiB of address space it takes less memory, and then fails where it does not for a user.
The sanitizer build reserves terabytes of address space, so it limits itself to 6 GiB of real memory.
When less than 4 GiB is left on the machine, the largest process of the fuzzer is killed and its
case runs again alone. No case is left out: a comparison that is killed alone too counts as a
harness failure, and a sanitizer run is listed as "not judged".
The log has a line for each of these steps, and at its end the least memory that was left.
Before this, the runners of `mutate` died, and their logs with them. In six runs of the same shard,
the three without a limit for the sanitizer build died and the three in an 11 GB memory cgroup did not.

## Reading the result

* A source leaves out what names the build and not the behaviour: `sqlite_compileoption_get()`
  returns the C compiler, and the two shells are built with different ones.
* `known.json` only labels. A labelled difference is still compared, counted and listed.
  Add an entry with each new issue, because `mutate` starts from its regression scenario.
* A cluster labelled `original varies` is no difference: the original gave several results for the
  case in 20 runs, and every result of ox-sqlite is one of them. Seen on damaged files, where
  `diff_run.sh`, which runs the original twice, can miss it.
* Planted bugs the sources do not catch: 2010 (WAL rollback after a cache spill) and 4007 (a cut
  `sqlite3_snprintf`). The scenarios of `corpus/mutants/` catch both in every CI run.
* The next run should use another `seed` in `plan.json`; the same seed gives the same cases.

**Bug hunter:** OxHunter
