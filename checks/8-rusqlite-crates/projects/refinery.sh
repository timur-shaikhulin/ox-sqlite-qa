. "$root/checks/8-real-projects/projects/refinery.sh"
# Its tests of SQLite are compiled only with the feature "rusqlite", which
# "rusqlite-bundled" does not turn on. One of them runs the command-line program
# as "refinery": that of the same build.
ARGS=(-p refinery -p refinery-core -p refinery_cli --no-default-features
  --features refinery/toml,refinery/rusqlite,refinery/rusqlite-bundled,refinery_cli/sqlite-bundled)
NO_DOCS=1 # (it has none)
prepare() {
  printf '#!/bin/sh\nexec "$CARGO_TARGET_DIR/debug/refinery" "$@"\n' >../bin/refinery
  chmod +x ../bin/refinery
}
