**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 1 = 2 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Rust version mismatch (rust-version is 1.93.0, whose std source has the quoted acosh formula; Rust main uses cmath), current-rustc control (SAME), duplicate #48 (atanh only), digit claims.

## Minimal reproduction

Build ox-sqlite with Rust 1.93.0, the oldest compiler its `Cargo.toml` allows (`rust-version = "1.93.0"`), and run each statement on an in-memory database:

```sql
SELECT acosh(1e308);
SELECT asinh(1e308);
SELECT asinh(-1e308);
SELECT acosh(1.0000000001);
SELECT acosh(1.000001);
SELECT acosh(2);
SELECT asinh(0.5);
SELECT asinh(-1e-9);
SELECT atanh(0.5);
```

Kept as `checks/6-variant-hunt-3/repro/asinh-acosh-oldest-rust.sh`; it runs the case `asinh_acosh_oldest_rustc` of the check's probe.

## Expected (original SQLite)

The nine results in one line:

```
709.88935582272598 709.88935582272598 -709.88935582272598 1.4142136208675862e-05 0.00141421344446382 1.3169578969248166 0.48121182505960347 -1.0e-09 0.54930614433405478
```

## Actual (ox-sqlite)

```
Inf Inf -Inf 1.4142136208733941e-05 0.0014142134444639284 1.3169578969248166 0.48121182505960347 -1.0e-09 0.54930614433405478
```

The first three results are infinite instead of about 709.9. The fourth is wrong from the 12th digit, the fifth from the 14th. The other four are the same.

Built with the CI's current Rust, the same probe gives SQLite's results in all nine (case `asinh_acosh_current_rustc`). So the result of a query depends on the compiler.

## Why a user would hit this

A project that stays on Rust 1.93 (a fixed toolchain, or the compiler of a distribution) and calls `acosh()` with numbers close to 1, or `asinh()` or `acosh()` with extremely large ones. Ordinary values such as `acosh(2)` are right.

## Suspected area

By the code: `math1!` in `crates/ox-sqlite/src/crt/posix.rs` makes `acosh` and `asinh` call the methods of Rust's `f64`. In Rust 1.93.0 (`library/std/src/num/f64.rs`) these are formulas of the standard library: `acosh` is `(self + ((self - 1.0).sqrt() * (self + 1.0).sqrt())).ln()`, where the sum overflows for 1e308. On Rust's main branch they call the C library's functions.

Related: #48 (fixed) was the same kind of fault in `atanh`, which has had its own formula since then.
