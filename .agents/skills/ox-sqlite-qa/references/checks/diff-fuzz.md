# Check 3: differential fuzzing

> Everything on this page runs in CI on Linux x64, from `checks/NAME/run.sh` of the check's pull request (see SKILL.md). Nothing here is run on your machine. One pull request covers one bounded part of this page; long jobs are split so each stays under 5 hours.

**Question:** what does volume find? SQLite's developers credit fuzzing as their most productive method. We have a stronger oracle than most fuzzers: exact agreement with the original, including the bytes of the database file. So wrong answers are caught too, not only crashes.

## Sources of inputs

1. **SQLancer as a generator.** Run it against stock SQLite with statement logging on, and replay the logged SQL through `run_corpus.sh`. Its generators reach query shapes people rarely write by hand. Its own oracles (NoREC, TLP) are not needed here.
2. **Corpora that already exist:** `$(ci/fetch_sqlite_src.sh)/test/fuzzdata*.db` (fuzzcheck can export their SQL and database files; see `fuzzcheck --help`), the SQL inside `$(ci/fetch_sqlite_src.sh)/test/*.test`, and sqllogictest files.
3. **Mutation of what found bugs before:** everything in `regressions/` and `corpus/`, changed a little at a time (values, types, clause order, added index, wrapped in a transaction).
4. **SQL and file together.** Like SQLite's own dbsqlfuzz: pair a scenario with a seed database whose bytes were lightly damaged or whose schema is unusual. Keep these in a separate folder: they score low on the Data axis.
5. **Coverage-guided fuzzing of the Rust crate** with `cargo fuzz`, feeding each input to both engines in one harness and aborting on any difference. Worth setting up once the cheaper sources dry up.

## Running

- Write each batch as `.sql` files into a dated folder under `candidates/` of the pull request and run `scripts/run_corpus.sh FOLDER`.
- Sort the `DIFF` list by cause before looking at any single case: hundreds of differences usually have a handful of causes. Minimize one per cause.
- Move scenarios that found a new bug, or that reach a feature no other scenario reaches, to `corpus/kept/`. Delete the rest.
- Remove nondeterministic statements at generation time instead of tolerating flaky results.
- This check never finishes. Run it whenever the machine is idle, and record the volume in `coverage.md`.

## Aim

New bugs live in new code. After each new SQLite version and each change of the translator or mappings, spend the first runs on the features those changes touch.
