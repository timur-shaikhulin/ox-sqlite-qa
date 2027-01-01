# The libraries on top of rusqlite

Programs rarely use rusqlite alone: a pool, a migration tool or an async wrapper sits on top. This check runs the own tests of seven such libraries with rusqlite 0.44 (SQLite's C code) and with ox-rusqlite, on every new version. Any difference fails it.

All of them are in [check 8](../8-real-projects/README.md) too, which is large and runs when asked for. This check uses its script and its projects, and adds what was missing there:

- the examples in their documentation;
- ox-rusqlite by its own name (`rusqlite = { package = "ox-rusqlite", ... }`), without our crate that stands in for rusqlite and accepts every feature;
- r2d2_sqlite's release for rusqlite 0.44;
- refinery's 28 tests of SQLite. They are compiled only with its feature `rusqlite`, which `rusqlite-bundled` does not turn on, so check 8 runs only tests of refinery that open no database (its project file still has to be corrected);
- rusqlite_migration with foreign keys off (`rusqlite_migration-fk-off`). Three of its tests expect that and fail with both engines otherwise, because SQLite is built here as in rusqlite's `bundled` feature, with foreign keys on.

## Results

ox-sqlite 0.2.1 (`4f329ef`, oxlift 0.2.34), SQLite 3.55.0, 2027-01-01, run 53168884226: no difference.

| Library | What was tested | Tests | Examples | By its own name |
|---|---|--:|--:|--:|
| [deadpool-sqlite](https://github.com/deadpool-rs/deadpool) | `d136be1` | 2 | 2 | 2 |
| [r2d2_sqlite](https://github.com/ivanceras/r2d2-sqlite) | 0.39.0 (`ce73c93`) | 10 | 2 | 10 |
| [refinery, refinery-core, refinery_cli](https://github.com/rust-db/refinery) | `d0e34a3` | 54 | none | 54 |
| [rusqlite_migration](https://github.com/cljoly/rusqlite_migration) | `5064861` | 86, and 3 that fail with both | 18 | 86, and the same 3 |
| the same, foreign keys off | | 89 | | |
| [rustyline](https://github.com/kkawakam/rustyline), history in SQLite | `59c6fb0` | 208 | 3 | 208 |
| [serde_rusqlite](https://github.com/twistedfall/serde_rusqlite) | `a13bfa8` | 18 | 2 | 18 |
| [tokio-rusqlite](https://github.com/programatik29/tokio-rusqlite) | `717869a` | 14 | 1 | 14 |

Each test ran twice with each engine. Some examples are only compiled, as their authors mark them `no_run`. Most of rustyline's tests are about editing a line and open no database.

The published packages ox-sqlite 0.2.1 and ox-rusqlite 0.2.1 have the sources of that commit.

### Does it notice a wrong result?

With a planted bug, each integer that a program reads through `Row` one too high, tests of six of the seven libraries fail (run 53168891498). Those of tokio-rusqlite do not: they run statements and close connections, and read no value.

### Releases that want an older rusqlite

The latest releases of four libraries do not accept rusqlite 0.44, so their repository's newest state was tested. Only rustyline's asks for 0.44. The other three still ask for 0.43, and both sides get 0.44 under that number, from the crate that stands in for rusqlite or from the changed line.

| Release | rusqlite it asks for |
|---|---|
| rustyline 19.0.0 | 0.40 |
| refinery-core 0.10.2 | up to 0.43 |
| rusqlite_migration 2.9.0 | 0.43 |
| deadpool-sqlite 0.15.0 | 0.43 |

### Features that were taken out

ox-rusqlite refuses some of rusqlite's features, as its document says under "Cargo features": encryption, loading C extensions, `pointer` and `rusqlite-macros`. deadpool-sqlite, r2d2_sqlite, serde_rusqlite and tokio-rusqlite offer them as options of their own, so Cargo refuses the changed line until they are removed. `rename.py` removes exactly those names and prints them. This only concerns somebody who changes the line inside such a library; a program that uses one needs the small crate that the document describes.

### Left out

- rusqlite_migration's `example-async`: the tokio-rusqlite-new it uses does not compile with ox-rusqlite (a known limitation, ox-sqlite#215).
- rustyline's `tests/rexpect.rs`: a terminal test without a history in SQLite.
