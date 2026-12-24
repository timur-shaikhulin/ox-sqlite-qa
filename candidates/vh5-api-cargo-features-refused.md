**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 1 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer checked the probe for a mistake (rusqlite accepts every name), compared the `[features]` of both crates and the sentence in the document, and looked for an older issue. It did not run anything again. The bug stood.

## Minimal reproduction

Some of rusqlite's Cargo features do not exist in ox-rusqlite, so Cargo refuses the dependency before anything is built. The probe runs `cargo metadata` for a package with one feature at a time.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```toml
[dependencies]
rusqlite = { package = "ox-rusqlite", path = "...", features = ["buildtime_bindgen"] }
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

`feature_names_of_other_builds` tries `sqlcipher`, `bundled-sqlcipher`, `bundled-windows`, `loadable_extension` and `with-asan`.

Kept as `checks/6-variant-hunt-5/repro/api-cargo-features-refused.sh`; it runs the cases `feature_buildtime_bindgen` and `feature_names_of_other_builds` of the check's probe.

## Expected (original SQLite)

Each line is a case and the features that Cargo refused.

```
feature_buildtime_bindgen	refused: none
feature_names_of_other_builds	refused: none
```

## Actual (ox-sqlite)

```
feature_buildtime_bindgen	refused: buildtime_bindgen
feature_names_of_other_builds	refused: sqlcipher bundled-sqlcipher bundled-windows loadable_extension with-asan
```

docs/ox-rusqlite.md says: "rusqlite's other features are accepted and change nothing, because the engine always has what they turn on." Six were tried that are not accepted. The features `bundled`, `bundled-full`, `modern-full`, `session`, `preupdate_hook`, `window`, `unlock_notify`, `csvtab` and `cache` are treated alike by both (`control_feature_names`).

For the features of SQLCipher the second half of the sentence is not true either: the engine has no encryption. A refusal may be the better answer there, but the document says something else.

## Why a user would hit this

A project has `features = ["bundled", "buildtime_bindgen"]` or a Windows section with `bundled-windows` and changes only the package's name. Cargo stops with an error about an unknown feature.

## Suspected area

The `oxlift:feature` lines at the top of `crates/ox-rusqlite/src/lib.rs`, from which `[features]` in the crate's `Cargo.toml` is made. The names are in `[features]` of rusqlite 0.44.0. By the two `Cargo.toml` files, not run, these are missing as well: `codec`, `in_gecko`, `bundled-sqlcipher-vendored-openssl`, `ffi-sqlite-wasm-rs`, `wasm-bindgen` and `wasm32-wasi-vfs`.

Related, but not the same:

- The document names the feature `pointer` and loading C extensions (`load_extension`) as not available. They are not in this issue. `loadable_extension` is for building an extension, not for loading one.
- That items of rusqlite 0.44 are missing in the crate is a separate report of the same check. This one is about the names of features.
