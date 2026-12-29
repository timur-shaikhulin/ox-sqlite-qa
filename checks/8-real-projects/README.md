# Real projects' own tests

Runs the tests of popular open-source programs and libraries twice: with SQLite's C code and with ox-sqlite in its place. The judge is the project's own tests, not a scenario of ours. How it works is described in `run.sh` and in `references/checks/real-projects.md` of the QA skill.

- `projects/NAME.sh`: one project, pinned to a commit. `SHARDS` lists those that run, each on its own runner.
- `standin.py`: makes the crate that takes rusqlite's place.
- `compare.py`: compares the results test by test.
- `repro/`: the small programs of the issues; `probe.sh` runs one with each engine.

A project without a `Cargo.lock` gets the newest versions of its dependencies in each run, the same on both sides.

## Results

The numbers below are of oxlift 0.2.23. All projects are run again with 0.2.31, the version meant for the release; its numbers replace these.

oxlift 0.2.23 (ox-sqlite `2f9958c`), SQLite 3.55.0, 2026-12-24: run 51673859205, and runs 51676546183 and 51689136090 for the projects with `-locks`.

The times are of all tests, added up. The tests are debug builds, in which ox-sqlite keeps its overflow checks while SQLite's C is optimized, so they overstate the cost of ox-sqlite. See "Speed" for release builds.

| Project | Tests | Same | Different; not usable | SQLite, s | ox-sqlite, s |
|---|--:|--:|---|--:|--:|
| [agent-of-empires-locks](https://github.com/agent-of-empires/agent-of-empires) | 1407 | 1407 |  | 159.5 | 156.2 |
| [agent-of-empires](https://github.com/agent-of-empires/agent-of-empires) | 1407 | 1402 | 5: reason 5 | 185.5 | 189.6 |
| [ai-memory-locks](https://github.com/akitaonrails/ai-memory) | 4930 | 4927 | 3: reason 3 | 1157.0 | 2085.0 |
| [ai-memory](https://github.com/akitaonrails/ai-memory) | 4930 | 4921 | 3: reason 3; 5: reason 5; 1 FLAKY: a slow test, stopped after 180 s in one round | 1786.7 | 3534.4 |
| [anki](https://github.com/ankitects/anki) | 788 | 788 |  | 114.8 | 184.8 |
| [application-services](https://github.com/mozilla/application-services) | 500 | 500 |  | 26.7 | 45.3 |
| [astarte-device-sdk](https://github.com/astarte-platform/astarte-device-sdk-rust) | 334 | 334 |  | 4.7 | 5.8 |
| [async-sqlite](https://github.com/ryanfowler/async-sqlite) | 39 | 39 |  | 0.3 | 0.6 |
| [bdk](https://github.com/bitcoindevkit/bdk) | 5 | 5 |  | 0.2 | 0.3 |
| [bliss-rs](https://github.com/Polochon-street/bliss-rs) | 60 | 60 |  | 26.2 | 30.8 |
| [buck2](https://github.com/meta/buck2) | 125 | 124 | 1: reason 2 | 7.5 | 11.9 |
| [cargo-unix](https://github.com/rust-lang/cargo) | 37 | 37 |  | 9.2 | 11.9 |
| [cargo](https://github.com/rust-lang/cargo) | 37 | 32 | 5: reason 1 | 6.7 | 67.6 |
| [cdk](https://github.com/cashubtc/cdk) | 1363 | 1363 |  | 1008.1 | 1041.3 |
| [codewhale](https://github.com/codewhale-hq/Codewhale) | 155 | 155 |  | 3.2 | 4.8 |
| [connectorx](https://github.com/sfu-db/connector-x) | 179 | 179 |  | 2.6 | 2.8 |
| [deadpool-sqlite](https://github.com/deadpool-rs/deadpool) | 2 | 2 |  | 0.0 | 0.0 |
| [deltachat](https://github.com/chatmail/core) | 1061 | 1061 |  | 242.2 | 458.1 |
| [denokv](https://github.com/denoland/denokv) | 6 | 6 |  | 0.4 | 0.5 |
| [destructive_command_guard](https://github.com/Dicklesworthstone/destructive_command_guard) | 286 | 285 | 1: reason 1 | 7.9 | 17.9 |
| [encore](https://github.com/encoredev/encore) | 69 | 69 |  | 21.7 | 22.1 |
| [findomain](https://github.com/Findomain/Findomain) | 14 | 14 |  | 0.2 | 0.4 |
| [fsrs-rs](https://github.com/open-spaced-repetition/fsrs-rs) | 8 | 8 |  | 0.9 | 1.9 |
| [garage](https://github.com/deuxfleurs-org/garage) | 54 | 54 |  | 145.2 | 145.7 |
| [git-branchless-unix](https://github.com/arxanas/git-branchless) | 441 | 441 |  | 205.0 | 287.6 |
| [git-branchless](https://github.com/arxanas/git-branchless) | 441 | 223 | 218: reason 1 | 202.6 | 9478.1 |
| [gitbutler](https://github.com/gitbutlerapp/gitbutler) | 202 | 202 |  | 6.4 | 11.2 |
| [glean](https://github.com/mozilla/glean) | 516 | 516 |  | 23.8 | 27.7 |
| [gluesql](https://github.com/gluesql/gluesql) | 343 | 343 |  | 23.1 | 25.6 |
| [halloy](https://github.com/squidowl/halloy) | 17 | 17 |  | 0.6 | 0.7 |
| [hickory-dns](https://github.com/hickory-dns/hickory-dns) | 73 | 73 |  | 6.2 | 7.7 |
| [himalaya](https://github.com/pimalaya/himalaya) | 897 | 897 |  | 57.8 | 71.1 |
| [ic-rosetta-icp](https://github.com/dfinity/ic) | 28 | 28 |  | 3.0 | 4.5 |
| [ic-rosetta-icrc1](https://github.com/dfinity/ic) | 43 | 43 |  | 709.2 | 681.9 |
| [iii](https://github.com/iii-hq/iii) | 73 | 73 |  | 172.7 | 278.7 |
| [imessage-exporter-locks](https://github.com/ReagentX/imessage-exporter) | 1086 | 1086 |  | 5.4 | 7.6 |
| [imessage-exporter](https://github.com/ReagentX/imessage-exporter) | 1086 | 1081 | 5 FLAKY: ox-sqlite#221 | 5.2 | 8.5 |
| [intelli-shell](https://github.com/lasantosr/intelli-shell) | 163 | 163 |  | 5.5 | 9.4 |
| [kache-locks](https://github.com/kunobi-ninja/kache) | 846 | 845 | 1: reason 1 | 29.8 | 72.0 |
| [kache](https://github.com/kunobi-ninja/kache) | 846 | 842 | 1: reason 1; 3: reason 5 | 19.5 | 56.3 |
| [kanidm](https://github.com/kanidm/kanidm) | 577 | 577 |  | 582.2 | 772.7 |
| [kingfisher](https://github.com/mongodb/kingfisher) | 27 | 27 |  | 1.2 | 1.5 |
| [laravel-locks](https://github.com/laravel/rust-framework) | 896 | 893 | 3: the `sqlite3` program is started on the file that is open (reason 1) | 72.6 | 87.5 |
| [laravel](https://github.com/laravel/rust-framework) | 896 | 892 | 3: the `sqlite3` program is started on the file that is open (reason 1); 1: reason 5 | 56.8 | 66.8 |
| [ldk-node](https://github.com/lightningdevkit/ldk-node) | 51 | 51 |  | 4.5 | 5.2 |
| [lighthouse](https://github.com/sigp/lighthouse) | 45 | 45 |  | 9.8 | 11.2 |
| [lrclib](https://github.com/tranxuanthang/lrclib) | 94 | 94 |  | 4.8 | 6.4 |
| [ludusavi](https://github.com/mtkennerly/ludusavi) | 591 | 591 |  | 5.0 | 5.1 |
| [matrix-rust-sdk](https://github.com/matrix-org/matrix-rust-sdk) | 319 | 319 |  | 29.2 | 38.7 |
| [mls-rs](https://github.com/awslabs/mls-rs) | 31 | 31 |  | 0.1 | 0.3 |
| [msime](https://github.com/metasequoiaime/msime) | 3183 | 3120 | 54: reason 4; 7 FLAKY: reason 4, 2 BOTH | 215.9 | 363.5 |
| [nushell](https://github.com/nushell/nushell) | 204 | 204 |  | 10.0 | 17.5 |
| [oha](https://github.com/hatoo/oha) | 50 | 50 |  | 0.5 | 0.5 |
| [openmls](https://github.com/openmls/openmls) | 574 | 574 |  | 127.4 | 148.1 |
| [pnpm](https://github.com/pnpm/pnpm) | 293 | 293 |  | 6.3 | 8.1 |
| [prql](https://github.com/PRQL/prql) | 27 | 27 |  | 6.6 | 9.7 |
| [r2d2_sqlite](https://github.com/ivanceras/r2d2-sqlite) | 10 | 10 |  | 0.2 | 0.2 |
| [reedline-locks](https://github.com/nushell/reedline) | 3618 | 3618 |  | 16.1 | 16.6 |
| [reedline](https://github.com/nushell/reedline) | 3618 | 3617 | 1: reason 5 | 16.2 | 16.6 |
| [refinery](https://github.com/rust-db/refinery) | 23 | 23 |  | 0.3 | 0.2 |
| [rtk](https://github.com/rtk-ai/rtk) | 3699 | 3696 | 1: ox-sqlite#216; 2 FLAKY: on the original too | 279.0 | 323.3 |
| [rusqlite_migration](https://github.com/cljoly/rusqlite_migration) | 89 | 86 | 3 BOTH | 0.5 | 0.8 |
| [rust4pm](https://github.com/aarkue/rust4pm) | 71 | 71 |  | 1.4 | 2.4 |
| [rustgis](https://github.com/opengeos/RustGIS) | 397 | 397 |  | 43.6 | 66.4 |
| [rustyline](https://github.com/kkawakam/rustyline) | 208 | 208 |  | 0.8 | 0.9 |
| [sea-orm](https://github.com/SeaQL/sea-orm) | 223 | 223 |  | 1.5 | 2.6 |
| [serde_rusqlite](https://github.com/twistedfall/serde_rusqlite) | 15 | 15 |  | 0.1 | 0.1 |
| [sqlite-compressions](https://github.com/nyurik/sqlite-compressions) | 10 | 10 |  | 0.3 | 0.3 |
| [sqlite-hashes](https://github.com/nyurik/sqlite-hashes) | – | – | does not compile: ox-sqlite#209 | – | – |
| [stacks-core](https://github.com/stacks-network/stacks-core) | 1226 | 1224 | 2 BOTH | 1007.6 | 1274.7 |
| [taskchampion](https://github.com/GothenburgBitFactory/taskchampion) | 455 | 455 |  | 115.9 | 117.0 |
| [tgrep-locks](https://github.com/microsoft/tgrep) | 324 | 257 | 66: reason 1; 1: reason 2 | 203.4 | 697.2 |
| [tgrep](https://github.com/microsoft/tgrep) | 324 | 66 | 66: reason 1; 1: reason 2; 191: reason 5 | 240.6 | 18.4 |
| [toasty](https://github.com/tokio-rs/toasty) | 935 | 935 |  | 12.2 | 20.4 |
| [tokio-rusqlite](https://github.com/programatik29/tokio-rusqlite) | 14 | 14 |  | 0.1 | 0.1 |
| [tokscale](https://github.com/junhoyeo/tokscale) | 3468 | 3468 |  | 105.2 | 101.2 |
| [trane](https://github.com/trane-project/trane) | 379 | 379 |  | 30.8 | 43.0 |
| [zcash_client_sqlite](https://github.com/zcash/librustzcash) | 1061 | 1061 |  | 2973.1 | 3246.2 |
| [zellij](https://github.com/zellij-org/zellij) | 68 | 68 |  | 24.3 | 25.2 |

69 projects (those with `-unix` and `-locks` not counted, `ic-rosetta` once): 39,405 tests, 38,823 SAME, 560 DIFF, 15 FLAKY, 7 BOTH.

SAME: the same result in both rounds with both engines. DIFF: steady on both, and different. FLAKY: not steady on an engine. BOTH: fails with both engines, so it says nothing. The reasons are below.

A second full run with oxlift 0.2.24 (ox-sqlite `cf5a660`, run 51694412670): 38,779 SAME, 608 DIFF, 11 FLAKY, 7 BOTH. No wrong result is among the changes. Of the 48 more DIFF, 47 are msime's counts of allocations, off by one or two (reason 4), and one is a test of application-services that failed in both rounds with the original and passed with ox-sqlite.

Some tests are not steady by themselves, so a FLAKY or a single DIFF on them says nothing: glean's `nofollows_contains_client_info_when_collection_disabled` (run 600 times and more on each engine, it failed with both, more often with ox-sqlite: which of two pings arrives first is a race in the test) and `test_pre_init_health_ping_exist`, encore's `a_deferred_message_keeps_its_place…` and application-services' `test_if_page_missing_behavior`.

### Why tests differ

1. **One process per database file.** The test opens one database file in two processes, or starts the `sqlite3` program on it; ox-sqlite makes the second one wait or refuses it. This is documented in "Differences from rusqlite" and "Other SQLite programs on Linux" of ox-sqlite's `docs/ox-rusqlite.md`. It decides whether a program can switch: cargo, for one, shares its cache database between all cargo processes, so here two of them wait for each other.
2. **Which process holds a lock.** The test asks the kernel for the id of the process that holds the lock on the file. ox-sqlite's locks belong to the open file and not to the process, so the kernel names none. The lock is there; the test assumes how SQLite makes it.
3. **A callback that waits for another thread.** The test's authorizer waits until another thread has committed to the same file. ox-sqlite's connections to one file take turns, so both wait for ever and the test times out. ox-sqlite's README names it: "A callback must not wait for another thread that uses the same file: both would wait for ever."
4. **Tests that count memory allocations.** msime's tests have an allocator that counts, and allow a query a certain number of allocations. ox-sqlite takes its memory from Rust's allocator, so its allocations are counted too; those of SQLite's C code never were. The results of the queries are the same.
5. **The link in the place of the journal**, new in oxlift 0.2.23 on Linux. While a database is open, `app.db-journal` is a symbolic link to the folder itself. Tests that copy or read all files of the folder, or look for a journal, fail on it: ox-sqlite#222. One test of laravel deletes the journal to make a commit fail; ox-sqlite's own journal has another name, so the commit succeeds. ai-memory's own code is refused as well: it makes a backup of its data folder before it changes its format, and allows no links there.

### What a program may have to change

- **The link** (5): turn on ox-rusqlite's feature `byte_range_locks`. The projects with `-locks` in their names are the same ones with it: all differences with reason 5, and the unsteady ones of ox-sqlite#221, are gone.
- **Several processes on one file** (1): open the database with the VFS `unix`, if it is not in WAL mode. `cargo-unix` and `git-branchless-unix` are the same projects with this one line changed: all 37 and 441 tests are the same then.
- **An allocator of its own without `alloc_zeroed`**: each open database then takes 4 GiB of real memory, which ended the runner of msime's tests twice. `projects/msime.alloc-zeroed.patch` adds the function to the allocator of the tests. ox-sqlite's README names this limit.

### Speed

A test counts as slow when it took more than three times as long and the original at least 50 ms. Such tests were repeated in a release build, or their SQL was, as a small program. Measured with oxlift 0.2.22:

| What | SQLite | ox-sqlite | |
|---|--:|--:|--:|
| deltachat: all migrations of a new database | 48 ms | 65 ms | 1.4x |
| buck2: 1000 times `DELETE ... IN` with 100 parameters | 22.8 ms | 33.9 ms | 1.5x |
| laravel: a recursive query of 1,000,000 rows | 92 ms | 218 ms | 2.4x |
| fsrs-rs: its query | 18.2 ms | 36.9 ms | 2.0x |
| fsrs-rs: reading 100,000 rows | 16.6 ms | 44.2 ms | 2.7x |
| ai-memory: 67 tests that fill in old rows | 15.4 s | 23.3 s | 1.5x |
| start a process and open a database | 0.9 ms | 2.0 ms | 2.2x |
| one insert in WAL mode, with that | 2.5 ms | 4.0 to 4.4 ms | 1.6 to 1.8x |

All tests of a project in a release build:

| Project | SQLite | ox-sqlite | |
|---|--:|--:|--:|
| deltachat | 197.9 s | 282.7 s | 1.4x |
| kache | 29.7 s | 63.0 s | 2.1x |
| rustgis | 29.8 s | 33.8 s | 1.1x |
| buck2 | 6.8 s | 8.9 s | 1.3x |
| rtk, 75 tests that start processes | 26.8 s | 27.9 s | 1.0x |
| msime | 309.2 s | 283.4 s | 0.9x |

The slowest tests of three more projects, in release builds with oxlift 0.2.25 (ox-sqlite `f992d99`):

| What | SQLite | ox-sqlite | |
|---|--:|--:|--:|
| ai-memory: all tests (run 51708594713) | 1378.7 s | 2299.7 s | 1.7x |
| iii: all tests but one, see below (run 51721199798) | 132.2 s | 147.9 s | 1.1x |
| stacks-core: 62 tests that were slow in a debug build (run 51721234058) | 8.5 s | 14.7 s | 1.7x |
| stacks-signer: keep the newest 400 rows of a signer, one test at a time (run 51725543517) | 0.107 s | 0.294 s | 2.7x |
| the same with `lto = "thin"` and `codegen-units = 1` | 0.099 s | 0.150 s | 1.5x |

The last two lines show what the build's settings do: ox-sqlite is Rust code, so the program's release profile applies to it, while the C library is compiled the same way each time.

iii's one test `dropped_span_count_survives_a_crash_after_flush` crashes a process with an open database. The dump of its memory takes 30 to 40 s with ox-sqlite (ox-sqlite#218), and the tests that run beside it wait for the machine meanwhile: with it all tests add up to 112.8 s with SQLite and 258.2 s with ox-sqlite, and single ones look 13 times as slow. Without it, or one test at a time, none of them is over three times.

Four tests of ai-memory's hooks take four times as long, also alone: 0.27 s with SQLite and 1.1 s with ox-sqlite. They search all files of the folder while the database is open, and the link (reason 5) leads them through that folder 40 times more, until Linux refuses the path. With `byte_range_locks` they take 1.3 times as long (run 51727232042).

Of all others in these tables for which SQLite needs at least 50 ms, none takes more than three times as long when it runs alone. In the full run of msime five short tests did; alone, one after another, they and a sixth one take 0.1 s with SQLite and 0.4 s with ox-sqlite in all, which is below the 50 ms for each. A query that gives the program many rows can: ox-sqlite#219. So can small reads by a connection opened read-only since oxlift 0.2.23: ox-sqlite#223.

deltachat's own release profile is `opt-level = "z"`, which then also applies to ox-sqlite: 318.5 against 668.1 s, 2.1x. The time above is with `[profile.release.package.ox-sqlite] opt-level = 3`. A program that compiles for size should do the same.

## Projects that cannot be switched

The swap replaces the crate rusqlite and nothing else.

| Project | Why not |
|---|---|
| atuin, holochain | their databases are sqlx's |
| maplibre/martin | rusqlite only wraps a raw handle of sqlx |
| citadel, wealthfolio | their databases are Diesel's |
| deno | raw handles and `ffi` functions |
| corrosion | a loadable extension and raw pointers |
| lair | needs SQLCipher |
| coding_agent_session_search | its database is another engine; rusqlite is only in tests |
| sea-query, bendsql | no tests that use SQLite |
| RustXNG, materialize | few tests use SQLite, in a very large build |
| tokio-rusqlite-new | does not compile with ox-rusqlite: ox-sqlite#215 |
