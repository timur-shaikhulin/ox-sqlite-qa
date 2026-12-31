# Rust's package manager; a SQLite database records when each file of its global cache was last used, for the garbage collection
REPO=rust-lang/cargo
COMMIT=75508e48b607ef099c71f8d8dd618afd1841688a
APT="libssl-dev pkg-config"
# The tests start the built cargo on small projects with a local registry.
ARGS=(-p cargo --lib --test testsuite)
# (the only tests of the code that uses SQLite)
FILTER='test(/global_cache_tracker::/) or test(/util::sqlite::/)'
# The first test of every process makes the link "t0" in one common folder;
# here each test is a process, and they would remove each other's.
THREADS=1
prepare() {
  # Two tests also run "cargo +stable" from $CARGO_HOME/bin, on the same database.
  rustup toolchain install stable --profile minimal --no-self-update >/dev/null 2>&1
  mkdir -p "$CARGO_HOME/bin"
  ln -sf "$(command -v rustup)" "$CARGO_HOME/bin/cargo"
}
OLD_API=1
