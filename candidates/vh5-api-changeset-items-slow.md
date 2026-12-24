**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared the quoted lines with the CI log (one run for the long case, two for the short one, 34 and 38 times), read the probe and the iterator on both sides, asked whether the new library instance (#37) explains the time (it is made once for each time through, and the time goes by the bytes), and looked for a documented limit and an older issue. It did not run anything again. The bug stood.

## Minimal reproduction

A program goes through the changes of a changeset (feature `session`) and asks only for the operation of each, not for the values. The changeset has 20,000 inserted rows with a blob of 5000 bytes each, about 100 MB. In ox-rusqlite this takes 28 times as long as in rusqlite.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. This is an excerpt of the probe.

```rust
// recorded by a Session, then taken as `cs: Changeset`:
// WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 20000)
//   INSERT INTO a SELECT i, zeroblob(5000) FROM n
// timed, the best of three:
let mut n = 0;
for _ in 0..20 {
    let mut it = cs.iter()?;
    while let Some(i) = it.next()? {
        n += i.op()?.number_of_columns();
    }
}
```

Kept as `checks/6-variant-hunt-5/repro/api-changeset-items-slow.sh`; it runs the case `time_long_changeset_items` of the check's probe.

## Expected (original SQLite)

CI prints one line with both times, here in full (run https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51610732702):

```
TIME time_long_changeset_items: original 98411 us, ox-sqlite 2791475 us
```

0.098 s for 20 times through the changeset, about 5 ms each.

## Actual (ox-sqlite)

```
DIFF	time_long_changeset_items	the original's time	more than 3 times the original's time
```

2.8 s, about 140 ms for each time through. Each side is a release build. The time is the least of three processes, each with the best of three rounds; the two engines take turns. The check calls it a difference when ox-sqlite takes more than three times as long and at least 20 ms more. This case was run in CI once so far.

A second case of the same run goes once through a changeset of 100 rows with 1,000,000 bytes each, so the same 100 MB in fewer changes:

```
TIME time_changeset_items_named: original 3466 us, ox-sqlite 117522 us
```

The original is too short there to count by itself. But the time of ox-rusqlite is nearly the same, 118 ms against 140 ms, with 200 times fewer changes. So here it goes by the bytes of the changeset, not by the number of its changes.

## Why a user would hit this

A program that syncs databases by changesets looks through one before it applies it: it counts the changes, or lists the tables they touch. By the numbers above this costs about 1.2 to 1.4 ms for each megabyte of the changeset instead of less than 0.1 ms. For a changeset of a few kilobytes that should not be noticed, but small ones were not measured.

## Suspected area

By the code, not measured separately. In `crates/ox-rusqlite/src/lib.rs`:

- `Changeset::iter` clones the whole changeset;
- `ChangesetIter::of` makes a new library instance and gives the clone to `sqlite3changeset_start`. That (`crates/ox-sqlite/src/lib.rs`) copies it into the instance's memory and then back into the clone;
- for each change, `ChangesetItem::of` copies all its old and new values out, whether the program asks for them or not.

rusqlite gives SQLite a pointer to the changeset, and asks for a value only when the program does.

Related, but not the same: #70 (closed) was that the copy made by `sqlite3changeset_start` was never freed.
