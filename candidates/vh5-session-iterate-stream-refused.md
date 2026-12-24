**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared the quoted lines with the CI output (one run), read the probe and `start_strm` on both sides, and searched the README, "Differences from rusqlite", the changelog and the issues for this function. The nearest thing to an accepted limit is the test list and the general sentence quoted below; neither tells a user that this function fails. It did not run anything again. The bug stood.

## Minimal reproduction

`ChangesetIter::start_strm` lists the changes of a changeset that is read from a stream. In ox-rusqlite the function is there and a program that uses it compiles, but every call fails with `SQLITE_MISUSE` (21), whatever the stream holds.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
let c = Connection::open_in_memory()?;
c.execute_batch(
    "CREATE TABLE a(id INTEGER PRIMARY KEY, x); CREATE TABLE b(id INTEGER PRIMARY KEY, x)")?;
let mut s = Session::new(&c)?;
s.attach::<&str>(None)?;
c.execute_batch("INSERT INTO a VALUES(1, 'x'), (2, NULL); INSERT INTO b VALUES(1, 2.5)")?;
let mut bytes = Vec::new();
s.changeset_strm(&mut bytes)?;

let mut data = &bytes[..];
let input: &mut dyn Read = &mut data;
let mut it = ChangesetIter::start_strm(&input)?; // error 21?
while let Some(item) = it.next()? {
    println!("{} {:?}", item.op()?.table_name(), item.op()?.code());
}
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

Kept as `checks/6-variant-hunt-5/repro/session-iterate-stream-refused.sh`; it runs the case `iterate_stream` of the check's probe.

## Expected (original SQLite)

The three changes. Each shows the table, the operation, which columns are the primary key, and for each column the type of the old and of the new value. (An insert has no old values, so the errors 21 inside the list are right.)

```
"a SQLITE_INSERT [1, 0] err(SqliteFailure 21)/Integer err(SqliteFailure 21)/Text" ; "a SQLITE_INSERT [1, 0] err(SqliteFailure 21)/Integer err(SqliteFailure 21)/Null" ; "b SQLITE_INSERT [1, 0] err(SqliteFailure 21)/Integer err(SqliteFailure 21)/Real"
```

## Actual (ox-sqlite)

`start_strm` itself fails, there is no iterator:

```
err(SqliteFailure 21: a changeset is read through `&mut dyn Read`: use Changeset)
```

## Why a user would hit this

A program receives a changeset from a file or over the network and wants to show or check what is in it before it applies it. `start_strm` is the function of rusqlite that goes through such a stream directly. After the switch to ox-rusqlite the program still builds, and the failure is only seen when it runs.

The message says to use `Changeset`. By the code, neither crate has a public function that makes a `Changeset` directly from bytes or a stream. There is a way around: `Changegroup::add_stream`, then `output` and `iter`. The case `stream_in_two_reads` does that with the same changes and gives the same list on both sides.

## Suspected area

By the code: `ChangesetIter::start_strm` in the module `session` of `crates/ox-rusqlite/src/lib.rs` does not look at its argument and always returns this error.

This is deliberate, but a user is not told of it:

- `platform/tests/crate/sqlite3/rusqlite-api.txt` leaves out rusqlite's own test of the function: "session::test::changeset_strm n/a: needs `unsafe` by design: the changeset is read through `& &mut dyn Read`". The argument is a shared reference to the reader, and safe Rust cannot read through that. rusqlite does it with a pointer cast.
- "Differences from rusqlite" in `docs/ox-rusqlite.md` does not name it. "No raw pointers" there says "Whatever needs one is not available" and lists what that is; this function is not in that list, and unlike a function that is missing it still compiles. The limits in `README.md` do not name it either.

The engine is not the cause: `sqlite3changeset_start_strm` of `ox-sqlite` has a test in `crates/ox-sqlite/tests/apitest.rs`. The other functions of the module that read a stream (`apply_strm`, `invert_strm`, `concat_strm`, `Changegroup::add_stream`) take `&mut dyn Read` and are not affected.

Related, but not the same: #153 (closed) was the error type of session streams whose reader or writer fails. Here nothing is wrong with the stream.
