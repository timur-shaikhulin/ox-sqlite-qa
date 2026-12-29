# Real projects' own tests

Runs the tests of popular open-source programs and libraries twice: with SQLite's C code and with ox-sqlite in its place. The judge is the project's own tests, not a scenario of ours. How it works is described in `run.sh` and in `references/checks/real-projects.md` of the QA skill.

- `projects/NAME.sh`: one project, pinned to a commit. `SHARDS` lists those that run, each on its own runner.
- `standin.py`: makes the crate that takes rusqlite's place.
- `compare.py`: compares the results test by test.
- `repro/`: the small programs of the issues; `probe.sh` runs one with each engine.

A project without a `Cargo.lock` gets the newest versions of its dependencies in each run, the same on both sides.

## Results

oxlift 0.2.32 (ox-sqlite `1396b2f`), SQLite 3.55.0, 2026-12-29: run 52504653999, all projects in one run.

The times are of all tests, added up. The tests are debug builds, in which ox-sqlite keeps its overflow checks while SQLite's C is optimized, so they overstate the cost of ox-sqlite. See "Speed" for release builds.

| Project | Tests | Same | Different; not usable | SQLite, s | ox-sqlite, s |
|---|--:|--:|---|--:|--:|
| [agent-of-empires-locks](https://github.com/agent-of-empires/agent-of-empires) | 1407 | 1407 |  | 192.8 | 191.4 |
| [agent-of-empires](https://github.com/agent-of-empires/agent-of-empires) | 1407 | 1402 | 5: reason 4 | 193.7 | 202.6 |
| [ai-memory-locks](https://github.com/akitaonrails/ai-memory) | 4930 | 4930 |  | 1179.6 | 1850.5 |
| [ai-memory](https://github.com/akitaonrails/ai-memory) | 4930 | 4930 |  | 1186.3 | 1881.2 |
| [anki](https://github.com/ankitects/anki) | 788 | 788 |  | 172.3 | 273.9 |
| [application-services](https://github.com/mozilla/application-services) | 500 | 498 | 2 FLAKY: failed once with the original | 16.0 | 24.1 |
| [astarte-device-sdk](https://github.com/astarte-platform/astarte-device-sdk-rust) | 334 | 334 |  | 5.2 | 6.6 |
| [async-sqlite](https://github.com/ryanfowler/async-sqlite) | 39 | 39 |  | 0.4 | 0.8 |
| [bdk](https://github.com/bitcoindevkit/bdk) | 5 | 5 |  | 0.2 | 0.3 |
| [bliss-rs](https://github.com/Polochon-street/bliss-rs) | 60 | 60 |  | 35.9 | 40.1 |
| [buck2](https://github.com/meta/buck2) | 125 | 124 | 1: reason 2 | 6.7 | 13.1 |
| [cargo-unix](https://github.com/rust-lang/cargo) | 37 | 37 |  | 10.7 | 12.5 |
| [cargo](https://github.com/rust-lang/cargo) | 37 | 32 | 5: reason 1 | 8.8 | 69.4 |
| [cdk](https://github.com/cashubtc/cdk) | 1363 | 1363 |  | 1014.6 | 1044.2 |
| [codewhale](https://github.com/codewhale-hq/Codewhale) | 155 | 155 |  | 4.7 | 7.6 |
| [connectorx](https://github.com/sfu-db/connector-x) | 179 | 179 |  | 2.4 | 2.6 |
| [deadpool-sqlite](https://github.com/deadpool-rs/deadpool) | 2 | 2 |  | 0.0 | 0.0 |
| [deltachat](https://github.com/chatmail/core) | 1061 | 1061 |  | 196.4 | 286.5 |
| [denokv](https://github.com/denoland/denokv) | 6 | 6 |  | 0.1 | 0.2 |
| [destructive_command_guard](https://github.com/Dicklesworthstone/destructive_command_guard) | 286 | 285 | 1: reason 1 | 11.3 | 20.2 |
| [encore](https://github.com/encoredev/encore) | 69 | 69 |  | 21.5 | 21.9 |
| [findomain](https://github.com/Findomain/Findomain) | 14 | 14 |  | 0.2 | 0.3 |
| [fsrs-rs](https://github.com/open-spaced-repetition/fsrs-rs) | 8 | 8 |  | 0.7 | 1.7 |
| [garage](https://github.com/deuxfleurs-org/garage) | 54 | 54 |  | 137.4 | 137.5 |
| [git-branchless-unix](https://github.com/arxanas/git-branchless) | 441 | 441 |  | 365.0 | 523.1 |
| [git-branchless](https://github.com/arxanas/git-branchless) | 441 | 223 | 218: reason 1 | 315.3 | 9551.9 |
| [gitbutler](https://github.com/gitbutlerapp/gitbutler) | 202 | 202 |  | 5.9 | 10.7 |
| [glean](https://github.com/mozilla/glean) | 516 | 516 |  | 29.0 | 37.7 |
| [gluesql](https://github.com/gluesql/gluesql) | 343 | 343 |  | 23.1 | 26.1 |
| [halloy](https://github.com/squidowl/halloy) | 17 | 17 |  | 0.7 | 0.8 |
| [hickory-dns](https://github.com/hickory-dns/hickory-dns) | 73 | 73 |  | 3.5 | 4.4 |
| [himalaya](https://github.com/pimalaya/himalaya) | 897 | 897 |  | 113.1 | 140.7 |
| [ic-rosetta-icp](https://github.com/dfinity/ic) | 28 | 28 |  | 13.4 | 9.6 |
| [ic-rosetta-icrc1](https://github.com/dfinity/ic) | 43 | 43 |  | 1155.4 | 1126.1 |
| [iii](https://github.com/iii-hq/iii) | 73 | 73 |  | 128.6 | 294.0 |
| [imessage-exporter-locks](https://github.com/ReagentX/imessage-exporter) | 1086 | 1086 |  | 8.4 | 13.3 |
| [imessage-exporter](https://github.com/ReagentX/imessage-exporter) | 1086 | 1086 |  | 5.1 | 8.2 |
| [intelli-shell](https://github.com/lasantosr/intelli-shell) | 163 | 163 |  | 3.3 | 6.0 |
| [kache-locks](https://github.com/kunobi-ninja/kache) | 846 | 845 | 1: reason 1 | 31.7 | 67.9 |
| [kache](https://github.com/kunobi-ninja/kache) | 846 | 845 | 1: reason 1 | 50.6 | 98.3 |
| [kanidm](https://github.com/kanidm/kanidm) | 577 | 577 |  | 592.0 | 791.3 |
| [kingfisher](https://github.com/mongodb/kingfisher) | 27 | 27 |  | 0.5 | 0.7 |
| [laravel-locks](https://github.com/laravel/rust-framework) | 896 | 893 | 3: the `sqlite3` program is started on the file that is open (reason 1) | 69.6 | 79.2 |
| [laravel](https://github.com/laravel/rust-framework) | 896 | 892 | 3: the `sqlite3` program is started on the file that is open (reason 1); 1: reason 4 | 61.2 | 73.4 |
| [ldk-node](https://github.com/lightningdevkit/ldk-node) | 51 | 51 |  | 3.8 | 4.8 |
| [lighthouse](https://github.com/sigp/lighthouse) | 45 | 45 |  | 10.0 | 21.6 |
| [lrclib](https://github.com/tranxuanthang/lrclib) | 94 | 94 |  | 3.8 | 5.6 |
| [ludusavi](https://github.com/mtkennerly/ludusavi) | 591 | 591 |  | 3.0 | 3.2 |
| [matrix-rust-sdk](https://github.com/matrix-org/matrix-rust-sdk) | 319 | 319 |  | 29.9 | 38.9 |
| [mls-rs](https://github.com/awslabs/mls-rs) | 31 | 31 |  | 0.1 | 0.2 |
| [msime](https://github.com/metasequoiaime/msime) | 3183 | 3077 | 97: reason 3; 6 FLAKY: reason 3; 1 FLAKY: a race in msime (below); 2 BOTH | 119.3 | 432.1 |
| [nushell](https://github.com/nushell/nushell) | 204 | 204 |  | 16.3 | 21.0 |
| [oha](https://github.com/hatoo/oha) | 50 | 50 |  | 0.3 | 0.3 |
| [openmls](https://github.com/openmls/openmls) | 574 | 574 |  | 155.4 | 186.1 |
| [pnpm](https://github.com/pnpm/pnpm) | 293 | 293 |  | 5.6 | 6.9 |
| [prql](https://github.com/PRQL/prql) | 27 | 27 |  | 6.7 | 9.8 |
| [r2d2_sqlite](https://github.com/ivanceras/r2d2-sqlite) | 10 | 10 |  | 0.1 | 0.1 |
| [reedline-locks](https://github.com/nushell/reedline) | 3618 | 3618 |  | 21.8 | 22.8 |
| [reedline](https://github.com/nushell/reedline) | 3618 | 3617 | 1: reason 4 | 23.5 | 23.9 |
| [refinery](https://github.com/rust-db/refinery) | 23 | 23 |  | 0.4 | 0.4 |
| [rtk](https://github.com/rtk-ai/rtk) | 3699 | 3697 | 1: ox-sqlite#216; 1 FLAKY: a race in the test, which uses no database (below) | 230.7 | 277.4 |
| [rusqlite_migration](https://github.com/cljoly/rusqlite_migration) | 89 | 86 | 3 BOTH | 0.7 | 1.2 |
| [rust4pm](https://github.com/aarkue/rust4pm) | 71 | 71 |  | 0.7 | 1.3 |
| [rustgis](https://github.com/opengeos/RustGIS) | 397 | 397 |  | 31.7 | 43.0 |
| [rustyline](https://github.com/kkawakam/rustyline) | 208 | 208 |  | 1.0 | 1.1 |
| [sea-orm](https://github.com/SeaQL/sea-orm) | 223 | 223 |  | 1.6 | 2.6 |
| [serde_rusqlite](https://github.com/twistedfall/serde_rusqlite) | 15 | 15 |  | 0.1 | 0.2 |
| [sqlite-compressions](https://github.com/nyurik/sqlite-compressions) | 10 | 10 |  | 0.3 | 0.3 |
| [sqlite-hashes](https://github.com/nyurik/sqlite-hashes) | – | – | does not compile: ox-sqlite#209 | – | – |
| [stacks-core](https://github.com/stacks-network/stacks-core) | 1226 | 1224 | 2 BOTH | 623.5 | 812.3 |
| [taskchampion](https://github.com/GothenburgBitFactory/taskchampion) | 455 | 455 |  | 195.2 | 200.4 |
| [tgrep-locks](https://github.com/microsoft/tgrep) | 324 | 257 | 66: reason 1; 1: reason 2 | 262.7 | 707.9 |
| [tgrep](https://github.com/microsoft/tgrep) | 324 | 66 | 66: reason 1; 1: reason 2; 191: reason 4 | 228.8 | 18.5 |
| [toasty](https://github.com/tokio-rs/toasty) | 935 | 935 |  | 10.4 | 18.4 |
| [tokio-rusqlite](https://github.com/programatik29/tokio-rusqlite) | 14 | 14 |  | 0.1 | 0.1 |
| [tokscale](https://github.com/junhoyeo/tokscale) | 3468 | 3468 |  | 55.1 | 67.5 |
| [trane](https://github.com/trane-project/trane) | 379 | 379 |  | 32.0 | 39.1 |
| [zcash_client_sqlite](https://github.com/zcash/librustzcash) | 1061 | 1061 |  | 2646.0 | 2888.9 |
| [zellij](https://github.com/zellij-org/zellij) | 68 | 68 |  | 23.5 | 24.2 |

69 projects (those with `-unix` and `-locks` not counted, `ic-rosetta` once): 39,405 tests, 38,796 SAME, 592 DIFF, 10 FLAKY, 7 BOTH. None of the differences is a wrong result.

SAME: the same result in both rounds with both engines. DIFF: steady on both, and different. FLAKY: not steady on an engine. BOTH: fails with both engines, so it says nothing. The reasons are below.

Of the 592: 294 are reason 1, 2 are reason 2, 97 are reason 3 (all msime), 198 are reason 4 and 1 is ox-sqlite#216. Of the 10 FLAKY, 6 are reason 3; the other four are named below.

All full runs, with the same 39,405 tests:

| oxlift | Run | SAME | DIFF | FLAKY | BOTH |
|---|---|--:|--:|--:|--:|
| 0.2.23 | 51673859205 | 38,823 | 560 | 15 | 7 |
| 0.2.24 | 51694412670 | 38,779 | 608 | 11 | 7 |
| 0.2.31 | 52429880149 | 38,798 | 595 | 5 | 7 |
| 0.2.32 | 52504653999 | 38,796 | 592 | 10 | 7 |

Since 0.2.23, 43 more of msime's tests that count allocations differ (47 more in 0.2.24 already). Without msime it is 506 DIFF then and 495 now. From 0.2.31 to 0.2.32 no difference outside msime came or went, except rtk's race named below. Gone are the eight differences of ai-memory, three of kache, and the unsteady tests of imessage-exporter (ox-sqlite#221).

Some tests are not steady by themselves, so a FLAKY or a single DIFF on them says nothing: glean's `nofollows_contains_client_info_when_collection_disabled` (run 600 times and more on each engine, it failed with both, more often with ox-sqlite: which of two pings arrives first is a race in the test) and `test_pre_init_health_ping_exist`, encore's `a_deferred_message_keeps_its_place…`, application-services' `test_if_page_missing_behavior`, `test_get_between` and `test_get_since`, trane's `test_decayed_reward`, and rtk's `hook_is_silent_and_succeeds_without_rtk`. The last was a DIFF with 0.2.31 and FLAKY in the other runs, where it failed with the original in the same way ("Broken pipe"): it writes to a shell that may have ended already, and neither the test nor the shell opens a database.

msime's `concurrent_closes_return_only_once_every_idle_connection_has_closed` ended in a timeout once with ox-sqlite in this run. Two threads open a new database at the same time, and msime's code reads and then writes in one savepoint. When the other thread writes in between, that is "database is locked" (`SQLITE_BUSY` or `SQLITE_BUSY_SNAPSHOT`), which no busy timeout waits for; the test's other thread then waits for ever. With the steps in a fixed order both engines answer the same. In a small program that only repeats this first opening it failed with both, but far more often with ox-sqlite: 5 failures in 8,698 rounds with SQLite, 368 in 8,093 with ox-sqlite (run 52520838447). A program with such a race may see it for the first time after the switch; `BEGIN IMMEDIATE` avoids it.

### Why tests differ

1. **One process per database file.** The test opens one database file in two processes, or starts the `sqlite3` program on it; ox-sqlite makes the second one wait or refuses it. This is documented in "Other processes and other SQLite programs" of ox-sqlite's `docs/limitations.md`. It decides whether a program can switch: cargo, for one, shares its cache database between all cargo processes, so here two of them wait for each other.
2. **Which process holds a lock.** The test asks the kernel for the id of the process that holds the lock on the file. ox-sqlite's locks belong to the open file and not to the process, so the kernel names none. The lock is there; the test assumes how SQLite makes it.
3. **Tests that count memory allocations.** msime's tests have an allocator that counts, and allow a query a certain number of allocations. ox-sqlite takes its memory from Rust's allocator, so its allocations are counted too; those of SQLite's C code never were. The results of the queries are the same.
4. **The folder in the place of the journal**, on Linux. While a database is open, `app.db-journal` is a folder (from 0.2.23 to 0.2.26 it was a link). Tests and programs that copy the files beside an open database one by one, or allow only regular files there, fail on it; tgrep's own code is one of them. One test of laravel deletes the journal as a file to make a commit fail, which a folder does not allow. `docs/limitations.md` names it under "Linux".

With 0.2.23 and 0.2.24 three tests of ai-memory failed for another reason: a callback waited for another thread that used the same file, and both waited for ever. Since 0.2.31 each connection has an instance of SQLite of its own, and the three pass.

### What a program may have to change

- **The folder** (4): turn on ox-rusqlite's feature `byte_range_locks`. The projects with `-locks` in their names are the same ones with it: all differences with reason 4 are gone.
- **Several processes on one file** (1): open the database with the VFS `unix`, if it is not in WAL mode. `cargo-unix` and `git-branchless-unix` are the same projects with this one line changed: all 37 and 441 tests are the same then.
- **An allocator of its own without `alloc_zeroed`**: each open database then takes 4 GiB of real memory, which ended the runner of msime's tests twice. `projects/msime.alloc-zeroed.patch` adds the function to the allocator of the tests. `docs/limitations.md` names this limit under "Memory".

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

Four tests of ai-memory's hooks take four times as long, also alone: 0.27 s with SQLite and 1.1 s with ox-sqlite. They search all files of the folder while the database is open, and the link that oxlift 0.2.23 to 0.2.26 made leads them through that folder 40 times more, until Linux refuses the path. With `byte_range_locks` they take 1.3 times as long (run 51727232042).

Of all others in these tables for which SQLite needs at least 50 ms, none takes more than three times as long when it runs alone. In the full run of msime five short tests did; alone, one after another, they and a sixth one take 0.1 s with SQLite and 0.4 s with ox-sqlite in all, which is below the 50 ms for each. A query that gives the program many rows can: ox-sqlite#219. So can small reads by a connection opened read-only since oxlift 0.2.23: ox-sqlite#223.

Ten projects again with oxlift 0.2.23 and 0.2.31, release builds, one test at a time (runs 52442237925 and 52442235394). Added up are the tests that took 20 ms or more on either engine, so the number of tests differs a little between the two:

| Project | 0.2.23: SQLite | ox-sqlite | | 0.2.31: SQLite | ox-sqlite | |
|---|--:|--:|--:|--:|--:|--:|
| ai-memory, 61 tests that were slow | 12.2 s | 15.1 s | 1.2x | 16.8 s | 22.1 s | 1.3x |
| himalaya | 18.8 s | 29.0 s | 1.5x | 24.5 s | 41.5 s | 1.7x |
| iii, without the crash test | 78.3 s | 84.6 s | 1.1x | 89.7 s | 115.3 s | 1.3x |
| ldk-node | 1.4 s | 1.4 s | 1.1x | 1.8 s | 2.2 s | 1.2x |
| lighthouse | 8.6 s | 9.7 s | 1.1x | 8.6 s | 9.6 s | 1.1x |
| lrclib | 2.5 s | 3.1 s | 1.2x | 2.5 s | 3.2 s | 1.3x |
| matrix-rust-sdk | 22.0 s | 26.6 s | 1.2x | 21.2 s | 25.7 s | 1.2x |
| msime | 60.0 s | 84.4 s | 1.4x | 47.6 s | 83.5 s | 1.8x |
| nushell | 2.2 s | 2.3 s | 1.1x | 2.3 s | 2.4 s | 1.1x |

anki has only two such tests (0.15 against 0.24 s).

Two things are slower with 0.2.31 than with 0.2.23, and the debug builds of the full run show both with 0.2.32 too:

- **iii: some tests wait a second, one three seconds.** `trace_storage_enable_disable_and_reenable_hot_apply` takes 0.02 s with SQLite, 0.05 s with 0.2.23 and 3.2 s with 0.2.31. The tests pass. In WAL mode, a write after the database's files were deleted is "database is locked" once the busy timeout is over, since 0.2.27; SQLite and 0.2.26 write at once. iii's tests delete their folder before they shut the archive down with a write, which is the likely reason. ox-sqlite's `docs/limitations.md` names it. The small program and the runs on each version are in the comments of pull request #76.
- **msime: two tests.** `batch_readings_match_scalar…` takes 0.26 s with SQLite and 2.7 s with 0.2.31 (0.19 and 1.3 s with 0.2.23), and `english_page_append…` 0.19 and 1.4 s (0.18 and 0.74 s). The cause is not known.

Now and then a test of ai-memory pauses for five seconds with ox-sqlite, the length of its busy timeout, and then passes: another test each time, seen in the full run with 0.2.32 and in run 52520348293. The comments of pull request #76 say how often, and with which versions.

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
