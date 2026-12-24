**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 1 = 2 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared the quoted line with the CI output, read the lookup on both sides (rusqlite 0.43.0 has the same one as 0.44.0), and compared the case with #143 and #144. It did not run anything again. The bug stood.

## Minimal reproduction

With the feature `extra_check` rusqlite looks a pragma's name up in SQLite's list, exactly as written. ox-rusqlite ignores the case of the letters.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// features = ["extra_check"]
let c = Connection::open_in_memory()?;
c.pragma_query_value(None, "USER_VERSION", |r| r.get::<_, i64>(0));
c.pragma_update(None, "User_Version", 5);
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-5/repro/api-extra-check-pragma-case.sh`; it runs the case `extra_check_pragma_upper_case` of the check's probe.

## Expected (original SQLite)

The value is the result of the two calls.

```
extra_check_pragma_upper_case	err(SqliteFailure 21: Invalid pragma "USER_VERSION") err(SqliteFailure 21: Invalid pragma "User_Version")
```

## Actual (ox-sqlite)

```
extra_check_pragma_upper_case	0 ()
```

Without the feature the names are not looked up. Names that do not exist are refused alike with it (`extra_check_pragma_names` is the same on both sides).

## Why a user would hit this

A project tests with ox-rusqlite and `extra_check` and ships a build with rusqlite: a pragma written in upper case passes the first and fails in the second. In the other direction nothing breaks, and SQLite itself ignores the case of a pragma's name, so this is a small difference. `extra_check` is also part of `modern-full` and `bundled-full`.

## Suspected area

`Connection::pragma_sql` in `crates/ox-rusqlite/src/lib.rs` asks with `WHERE name = ? COLLATE NOCASE`. rusqlite's `push_pragma` in `src/pragma.rs` asks with `WHERE name = ?`.

Related, but not the same:

- #143 (closed) and #144 (closed) were checks of `extra_check` that ran without the feature.
