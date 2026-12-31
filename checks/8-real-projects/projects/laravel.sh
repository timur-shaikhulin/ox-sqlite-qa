# Laravel for Rust, a web framework: its database layer (query builder, models, schema,
# migrations) and its queues over SQLite
REPO=laravel/rust-framework
COMMIT=8b586744f086862b6af4f54a32d15e9245422e7f
APT=sqlite3 # (the tests of schema dumps start the command-line program)
# As in the project's CI, but without the servers of the other databases: the
# tests that need one are #[ignore]d. The suites core, http and validation
# open SQLite in a small part of their tests only and are left out, for the build.
ARGS=(--all-features --test database --test queue
  --test model_users --test two_factor --test relation_cycles --test future_depth)
OLD_API=1
