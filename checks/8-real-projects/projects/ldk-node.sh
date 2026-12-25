# A Lightning node library; its key-value store (channel monitors, payments, wallet state) is in SQLite
REPO=lightningdevkit/ldk-node
# (the last commit with rusqlite: the next one replaces it by sqlite-thin, a binding of its own)
COMMIT=bf0a9d5037587355a15121a4850c8b628ac7df74
ARGS=(--lib)
# (the library's other unit tests open no database; those in tests/ need bitcoind and electrs)
FILTER='test(/^io::sqlite_store::/) or test(/^payment::forwarding_store::/)'
# A test migrates a database written by the published version 0.7.0, whose
# source is patched in two ways: rusqlite::DatabaseName is gone since 0.36, and it is
# built as a Rust library only (its cdylib would have the same file name as this one's).
prepare() {
  mkdir published
  curl -sSfL --retry 5 -A generic-client https://static.crates.io/crates/ldk-node/ldk-node-0.7.0.crate -o published/crate
  echo "d830ef2d6b00f089fb6e3ac845370ebf0f35f9d11ce81b3a097c1580d2dce358  published/crate" | sha256sum -c
  tar xzf published/crate -C published
  sed -i 's/Some(rusqlite::DatabaseName::Main)/Some("main")/' published/ldk-node-0.7.0/src/io/sqlite_store/*.rs
  sed -i '/^crate-type = \[/,/^\]/d' published/ldk-node-0.7.0/Cargo.toml
}
