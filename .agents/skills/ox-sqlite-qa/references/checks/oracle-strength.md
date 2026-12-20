# Check 1: oracle strength

> Everything on this page runs in CI on Linux x64, from `checks/NAME/run.sh` of the check's pull request (see SKILL.md). Nothing here is run on your machine. One pull request covers one bounded part of this page; long jobs are split so each stays under 5 hours.

**Question:** if ox-sqlite had a bug, would our tests notice? Until this is measured, green tests mean nothing. A recent re-test of eleven C-to-Rust translation systems found that their own checks caught between 20% and 91% of planted bugs, and that most real defects sat on inputs the checks never ran.

## Method

1. In the check script, copy the ox-sqlite source (`ci/fetch_ox_src.sh`) to a scratch folder on the runner. Mutants exist only there and are never committed.
2. Plant one bug at a time (a mutant). At least 100 mutants, spread over the modules that matter most: B-tree, pager, WAL, VDBE, record and varint encoding, `printf`, numeric parsing and casts, date functions, JSON, the expression evaluator.
   - Use `cargo mutants` if it handles the crate (limit it with `--file` and `--shard`), otherwise plant by hand.
   - Typical mutants for translated code: `<` to `<=`, `+1` dropped, a wrapping operation made non-wrapping or the reverse, `i32` to `u32` in a cast, a swapped argument, an early return removed, a constant changed, a `memcpy` length off by one.
   - Skip mutants that do not compile or that change nothing observable (dead code, debug-only code).
3. For each mutant, rebuild the shell (`ci/build_ox.sh COPY OUT`), point `OX_SQLITE3` at it and run the oracle sets in order, stopping at the first that fails: the regression suite, the smoke oracles, the full oracles, then every corpus from checks 2 and 3 that exists.
4. Record for each mutant: file, function, the change, and which set caught it or `survived`.

## Result

- Write `reports/oracle-strength.md`: catch rate per oracle set and per module, and the list of survivors. While ox-sqlite is private, describe a survivor by module and kind of change only, without quoting its code.
- Split the mutants over several jobs or nights: a rebuild per mutant is slow.
- Open one issue labelled `qa-gap` per module whose catch rate is below 80%, listing its survivors. Each survivor is a kind of real bug that would reach users today.
- For each survivor, write a scenario that kills it and add it to `corpus/mutants/`. Then rerun: the rate must go up.

Repeat this check after every large change of the oracles, and at least before each release.
