# Check 8: real projects

Goal: programs that people really use keep working when their SQLite is ox-sqlite. The judge is not a scenario of ours but the project's own tests.

## Method

1. **Choose.** Popular open-source projects (stars, downloads) whose tests use SQLite through `rusqlite`, because `ox-rusqlite` replaces just that. A project that uses `libsqlite3-sys` directly, `Connection::handle()`, sqlx, Diesel or a loadable extension cannot be switched and is not a candidate; say so in the check's README instead of forcing it.
2. **Pin.** `checks/8-real-projects/projects/NAME.sh` names the repository, the full commit, the packages and features to test. No source of a project is copied here; CI fetches it.
3. **Switch.** A stand-in crate named `rusqlite` passes on the items of the real rusqlite (original side) or of `ox-rusqlite` (ox side). It replaces rusqlite in the whole dependency tree, so libraries between the project and SQLite are switched too. Both sides have the same project code, the same stand-in and SQLite 3.55.0.
4. **Compare.** Every test runs in its own process, twice on each engine. Only a test that is steady on both engines and differs is a finding. A test that fails on both sides or is not steady says nothing about ox-sqlite; it stays in the list with that mark.
5. **Follow up.** For each difference: is it a documented limit, a known issue, the version of rusqlite's API, the test's own assumption (time, order), or a bug? A bug is reduced to a small program without the project and filed like any other. A documented limit that stops a popular project is worth a line in the summary, since it tells the owner what switching costs in practice.

## Rules

- A project's code is third-party code: it runs as a separate user without this job's variables. Pin a full commit.
- Change a project only by `projects/NAME.*.patch`, for both sides alike, only to make it build with the version of rusqlite's API that ox-rusqlite follows, and say why in the patch. One exception: a documented limit of ox-sqlite may be avoided in the way its documentation names, when the limit would stop the run (`msime`: its allocator without `alloc_zeroed` takes all the memory) or to show that the way works; then the same project also runs without the patch where it can (`cargo` and `cargo-unix`). The README lists these as what switching costs.
- Leave tests out only when they need a network, a service or a device, and name the reason beside the filter. Never leave out a test because ox-sqlite fails it.

## Done when

At least 15 popular projects ran, every steady difference has an issue or a named, documented reason, and the README lists each project with its result.
