**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 3 = 3 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: A version mismatch (the rusqlite 0.44.0 source has the recursion), the probe texts, a documented difference, and a duplicate (no issue covers prepare with several statements; #96 is execute_batch). rusqlite's prepare_with_flags calls self.prepare on the tail and passes on any error except Empty. ox-rusqlite returns MultipleStatement as soon as a second statement is prepared.

## Minimal reproduction

`Connection::prepare` takes one statement. For a text of three, the error can be another one than in rusqlite. `rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// c has only the table t
for sql in [
    "SELECT 1; SELECT 2; SELECT 3",
    "SELECT 1; SELECT 2; bad(",
    "SELECT 1; SELECT 2; SELECT * FROM missing",
    "SELECT 1; SELECT * FROM missing; bad(",
] {
    println!("{}", c.prepare(sql).err().unwrap());
}
```

Kept as `checks/6-variant-hunt-4/repro/prepare-tail-error-differs.sh`; it runs the case `prepare_tail_two_more` of the check's probe.

## Expected (original SQLite)

The value of the original in each CI row (case, value):

```
prepare_tail_two_more	Multiple statements provided | near "bad": syntax error in  bad( at offset 1 | no such table: missing | no such table: missing
```

## Actual (ox-sqlite)

```
prepare_tail_two_more	Multiple statements provided | Multiple statements provided | Multiple statements provided | no such table: missing
```

The four errors are separated by ` | `. The second and the third differ. Both sides refuse all four texts. The case `prepare_tail_one_more`, with texts of two statements, is the same on both sides.

## Why a user would hit this

A program gives `prepare` a script by mistake, or text that a user typed, and shows the error or acts on its kind (`Error::MultipleStatement` or `Error::SqlInputError`). It is rare.

## Suspected area

By the code: `Connection::prepare_with_flags` of rusqlite (`src/lib.rs`) calls `self.prepare` for the rest of the text, which does the same for its own rest. So all statements are prepared, and an error in a later one is returned in place of `MultipleStatement`. In `crates/ox-rusqlite/src/lib.rs`, `prepare_with_flags` returns `MultipleStatement` as soon as a second statement is prepared.
