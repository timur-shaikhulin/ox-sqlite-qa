**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Quotes: the 8 SQL result lines and both hash lines match suite2.log and core.tsv verbatim. Nondeterminism: core.tsv marks both cases DIFF, and part.sh runs each engine twice and writes FLAKY if the runs disagree. Version: both engines report 3.55.0 with the same source id, and math_1_asinh's sampled DIFF is absent (SAME) as expected for such narrow ranges. Code: posix.rs asinh switches with `a > LARGE` and `a > 2.0`. I evaluated the formulas in Python (no SQLite engine): libm's asinh in glibc 2.39 gives the original's digits for all sampled numbers, and ox-sqlite's formulas give its CI digits, both times one unit in the last place apart. A 50-digit calculation, rounded to a double, agrees with the original at every sampled number inside the ranges, so 'wrong' is fair and it is not mere C library noise.

## Minimal reproduction

```sql
SELECT 'asinh(2.0000006928)', typeof(asinh(2.0000006928)), printf('%!.17g',asinh(2.0000006928));
SELECT 'asinh(-2.0000012158)', typeof(asinh(-2.0000012158)), printf('%!.17g',asinh(-2.0000012158));
SELECT 'asinh(268435457.0)', typeof(asinh(268435457.0)), printf('%!.17g',asinh(268435457.0));
SELECT 'asinh(268435521.0)', typeof(asinh(268435521.0)), printf('%!.17g',asinh(268435521.0));
```

Kept as `regressions/ISSUE_NUMBER.sql`; every CI run checks it. The four lines were first run as part of a longer script.

## Expected (original SQLite)

```
asinh(2.0000006928)|real|1.4436357850083463
asinh(-2.0000012158)|real|-1.4436360189009674
asinh(268435457.0)|real|20.101268239963705
asinh(268435521.0)|real|20.101268478382256
```

## Actual (ox-sqlite)

```
asinh(2.0000006928)|real|1.4436357850083466
asinh(-2.0000012158)|real|-1.4436360189009676
asinh(268435457.0)|real|20.101268239963702
asinh(268435521.0)|real|20.101268478382252
```

The difference is in the 17th digit only. It appears for some of the numbers in two narrow ranges, for both signs:

- from just above 2 to about 2.0000019;
- from just above 268435456 (2^28) to 268435711.

The check's probe compares the exact bits of many values in and around both ranges. It prints one hash for each group. The original is first, ox-sqlite second:

```
asinh_just_above_2	below*1 4243c212/0 below*-1 ae6dfd92/0 2*1 d0acb71c/0 2*-1 d0ad909c/0 above*1 f89c9427/0 above*-1 816f1da7/0 next*1 db28248a/0 next*-1 af8a788a/0	below*1 4243c212/0 below*-1 ae6dfd92/0 2*1 d0acb71c/0 2*-1 d0ad909c/0 above*1 1bc6873d/0 above*-1 c4e3a6bd/0 next*1 db28248a/0 next*-1 af8a788a/0
asinh_just_above_2pow28	below*1 96a68cdb/0 below*-1 7aa2445b/0 2^28*1 6e2a5140/0 2^28*-1 6e2977c0/0 above*1 d6de1f52/0 above*-1 f48eced2/0 next*1 48513e52/0 next*-1 a9cb3f52/0	below*1 96a68cdb/0 below*-1 7aa2445b/0 2^28*1 6e2a5140/0 2^28*-1 6e2977c0/0 above*1 a6ad463f/0 above*-1 b38e13bf/0 next*1 48513e52/0 next*-1 a9cb3f52/0
```

Only the groups `above` differ. The numbers below, at the limit itself, and after the range (`next`) are the same.

## Why a user would hit this

Hardly ever: it needs `asinh` of a number in one of the two ranges and a comparison of all digits.

## Suspected area

By the code: `asinh` in `crates/ox-sqlite/src/crt/posix.rs`. It has glibc's three formulas and changes from one to the next with `a > 2.0` and `a > LARGE` (2^28). From knowledge of its source (not checked here), glibc's `asinh` compares only the high 32 bits of the number with those of 2 and 2^28. So it still uses the lower formula until these bits change: up to 2 + 2^-19 (2.0000019073486328) and 2^28 + 256 (268435712). These are the ends of the two ranges.

Related, but not the same: #92 (closed) was the formulas of Rust 1.93's standard library. The function with the fault here is the one that fixed #92, and it does not depend on the compiler's version. #89 (closed) was the same kind of last-digit fault in `atanh`.
