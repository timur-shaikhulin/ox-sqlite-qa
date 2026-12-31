# A build system; the materializer's state, the dep files and incremental actions of its daemon are in SQLite, and so is a store that swaps values out of memory (several connections, attached files)
REPO=meta/buck2
COMMIT=38418a66999070c2910bc6949b0baf4395ad98ec
# (it uses unstable features; this is the version it names)
TOOLCHAIN=nightly-2026-09-24
ARGS=(-p pagable_storage -p buck2_common -p buck2_execute_impl --lib)
# What opens a database; the other tests of the two crates of buck2 are about files, hashes and configuration.
FILTER='package(pagable_storage) or test(/sqlite/) or test(/^materializer::tests::/)'
OLD_API=1
