# Check 4: where Rust behaves differently from C

> Everything on this page runs in CI on Linux x64, from `checks/NAME/run.sh` of the check's pull request (see SKILL.md). Nothing here is run on your machine. One pull request covers one bounded part of this page; long jobs are split so each stays under 5 hours.

**Question:** which behaviors changed just because the code is now Rust? In another Rust rewrite of SQLite, most bugs found by its simulator were plain panics, and the largest group was in the B-tree.

## Panics

C keeps going where Rust stops: an index past the end, a slice out of range, `unwrap` on `None`, integer overflow in a checked build, a failed `RefCell` borrow, a too-deep recursion.

- Build `OX_SQLITE3` with `overflow-checks = true` and `debug-assertions = true` in addition to the release build, and run every corpus on both builds.
- Any `panicked at` on stderr, exit code 101 or abort is a bug with the category `panic`, even when the release build gives the right answer. Through the C interface a panic may unwind across FFI: that is a crash for the user.
- Search the translated source for `unwrap`, `expect`, `unreachable!`, `panic!`, indexing in hot paths and `as` casts that narrow, and aim scenarios at them.

## Integer semantics

Translated arithmetic must keep C's behavior: wrapping for unsigned, the original's actual behavior for signed, implicit promotions to `int`, shifts by the width or more, `char` signedness, division and remainder of negative numbers, casts between float and integer at the edges (`NaN`, infinities, values past `i64`).
Aim at: `i64::MIN` and `i64::MAX` in arithmetic, `abs`, `-x`, `CAST`, `round`, `%`, bit shifts, varint boundaries (1, 2, 9 bytes), page and cell offsets near 65535, lengths near 2^31.

## Text and numbers

C's `strtod`, `atoi`-style loops and `printf` accept and print things that Rust's `parse` and `format!` do not. Compare `printf`/`format` with every conversion and flag, text-to-number casts with leading spaces, signs, hex, exponents and trailing garbage, and float output at 15 to 17 digits.

## Memory model, for code that keeps `unsafe`

- Run the smoke oracles and regression suite under Miri (`cargo +nightly miri test`) where they fit: aliasing and provenance errors do not show in normal runs.
- Run the corpora on a build with AddressSanitizer and, for threaded scenarios, ThreadSanitizer.
- Structs moved from byte storage to real Rust structs are the first target: field layout, padding, alignment, unions, bitfields, and any code that reads the struct as bytes.

## Zero and empty

Empty string, zero-length blob, empty table, zero rows, `NULL` in every position, a database with no pages beyond the header. Translations often lose the final partial buffer or mishandle empty input.

## Threads

Scenarios with several connections and threads through rusqlite: shared cache off, WAL on, busy handler, `SQLITE_BUSY` paths. Compare outcomes, not timing.
