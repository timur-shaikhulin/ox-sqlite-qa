# Schema migrations for several databases; the tests for SQLite
REPO=rust-db/refinery
COMMIT=d0e34a38be44b4bba617116e95f33efb98309588
# Its tests of SQLite are compiled only with the feature "rusqlite", which
# "rusqlite-bundled" does not turn on. One of them runs the command-line program
# as "refinery": that of the same build.
ARGS=(-p refinery -p refinery-core -p refinery_cli --no-default-features
  --features refinery/toml,refinery/rusqlite,refinery/rusqlite-bundled,refinery_cli/sqlite-bundled)
prepare() {
  printf '#!/bin/sh\nexec "$CARGO_TARGET_DIR/debug/refinery" "$@"\n' >../bin/refinery
  chmod +x ../bin/refinery
}
