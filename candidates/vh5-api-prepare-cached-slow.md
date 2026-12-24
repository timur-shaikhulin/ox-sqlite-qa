**Bug hunter:** OxHunter

**Likelihood:** Feature 3 × Data 2 × Defaults 1 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared the quoted lines with the CI log, asked whether it is noise (57 times, and about 150 times in the earlier run with 20,000 statements), read the probe and the cache on both sides, looked for another cost that grows with the number of statements, and compared the case with #61, #62 and #155. It did not run anything again. The bug stood.

## Minimal reproduction

A connection keeps 5000 prepared statements in its cache and uses them in turn. In ox-rusqlite each `prepare_cached` takes longer the more statements the cache holds. In rusqlite it does not depend on that. The default is 16 statements; the program has to raise it.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. This is an excerpt of the probe.

```rust
let c = Connection::open_in_memory()?;
c.set_prepared_statement_cache_capacity(5000);
let sql: Vec<String> = (0..5000).map(|i| format!("SELECT {i}")).collect();
// timed, the best of three:
for _ in 0..100 {
    for s in &sql {
        let _: i64 = c.prepare_cached(s)?.query_row([], |r| r.get(0))?;
    }
}
```

Kept as `checks/6-variant-hunt-5/repro/api-prepare-cached-slow.sh`; it runs the case `time_long_prepare_cached` of the check's probe.

## Expected (original SQLite)

CI prints one line with both times, here in full (run https://github.com/timur-shaikhulin/ox-sqlite-qa/actions/runs/51610732702):

```
TIME time_long_prepare_cached: original 95232 us, ox-sqlite 5473500 us
```

0.095 s for 500,000 uses of a cached statement, about 0.2 us each.

## Actual (ox-sqlite)

```
DIFF	time_long_prepare_cached	the original's time	more than 3 times the original's time
```

5.5 s, about 11 us for each use: 57 times as long. Each side is a release build. The time is the least of three processes, each with the best of three rounds; the two engines take turns. The check calls it a difference when ox-sqlite takes more than three times as long and at least 20 ms more. An earlier run (51609649915), with fewer calls and larger sizes, gave the same verdict, but the original needed less than 50 ms there.

A second case of the same run has 20,000 statements in the cache and only calls `prepare_cached` for each of them once in a round, without running it:

```
TIME time_prepare_cached_of_20000: original 2158 us, ox-sqlite 688856 us
```

That is about 0.1 us for each call in rusqlite and 34 us in ox-rusqlite. The original is far too short there to count by itself. It is here because it shows that the cost grows with the size of the cache: 11 us with 5000 statements, 34 us with 20,000.

## Why a user would hit this

`prepare_cached` itself is used everywhere, but this needs a cache of thousands of statements that are all in use: a program makes many different SQL texts, for example one for each table or each combination of filters, and raises the capacity so that all of them stay prepared. CI shows it for 5000 and 20,000 statements. Smaller caches were not measured. With the default capacity of 16 it should not matter, by the code.

## Suspected area

By the code: `Connection::prepare_cached` and `Connection::cache_insert` in `crates/ox-rusqlite/src/lib.rs`. The cache is a list. `prepare_cached` looks for the text from the start of the list, and `cache_insert`, when the statement goes back, compares its text with every statement that is left. Then it is put at the end. In this case, where the statements are used in turn, the first search ends at once and the second goes through the whole list. rusqlite's cache (`src/cache.rs`) is a `LruCache` with a hash table.

Related, but not the same: #62 (closed) was `prepare_cached` of a statement with many columns. #155 (closed) was that the cache kept a text twice. The search in `cache_insert` is what keeps a text only once now; in the source from before that fix it was not there. The search in `prepare_cached` was.
