# Old bugs again, on each new version

Every bug report has a script in `checks/*/repro/` that exits 1 while the bug is there (or a scenario in `regressions/`, which the suite runs). This check runs all the scripts, so a repaired bug that returns is seen before the next release: #37, #110 and #189 of ox-sqlite came back unnoticed.

It runs every night, on a manual run (so also for the commit of a release) and on a pull request that touches this folder; not on pushes. Most scripts only name cases of a test program; here each program runs once, and all its bugs are judged from its table. That makes about 35 programs for 140 scripts, split over ten runners.

| Result | Meaning | Fails the run |
|---|---|---|
| ok | repaired, and still so | no |
| **IS BACK** | a repaired bug differs again, or an accepted one differs in a new way | **yes** |
| SLOW | over the usual limit of 3 times, but below the limit that the list gives this bug | no |
| known | an open issue, still there | no |
| MAY BE FIXED | open or accepted on the list, and no difference any more | no |
| accepted | closed, though a difference is left | no |
| **UNSTEADY** | a case of a repaired bug gives different answers from run to run, twice | **yes** |
| **BROKEN** | the test did not get through, twice, or it has no such case | **yes** |

**`list.tsv`** says what is expected of each script. It is kept by hand, so that a result does not depend on when somebody closes an issue:

- A bug is repaired (`MAY BE FIXED`): check it, close the issue, and set `open` to `fixed` (`fixed-slow` if it is about time: it fails only when it is too slow twice).
- A bug is filed: add its script with `open`, in the shard that has other scripts of the same program, if there are any. Until then the shard `new` runs it and shows the result, which decides nothing.
- Four repaired time bugs have a limit of their own, 5 times, because what is left of them lies around the usual 3 and the runner decided the result. Between 3 and 5 they are shown as `SLOW`. Their own checks still use 3.

  | Issue | When filed | Since the repair |
  |---|---|---|
  | #54 | 9 to 28 times | 2.3 to 3.3 (the case without the bug: 2.8) |
  | #61 | 32 times | 3.1 to 3.8 (the lead developer called this another matter when closing it) |
  | #198 | 57 times | 2.9 |
  | #203 | 28 times | 2.1 to 3.2 |
- A bug is accepted as a known limitation (its issue has the label `known-limitation`): set `open` to `accepted`. This needs a pattern of what may differ. All else counts as `IS BACK`. A time has no upper limit there, so read the times that the run prints.
- Five accepted scripts have the pattern `.*`, for #215, #216, #218, #222 and #223 (each is a program of its own, with one line as its result): any difference of them passes, also a new one. Read what they print. Holding #216 to its known output is still to be done.
- #96 is accepted for one case: `execute_batch("PRAGMA incremental_vacuum")` frees all pages with ox-rusqlite 0.2 and one page with rusqlite 0.44.0, which repaired that after the release (its #2061).

Reproductions for Windows are in `checks/9-windows`.

`selftest.sh` checks the judging with fake programs; the shard `new` runs it first.
