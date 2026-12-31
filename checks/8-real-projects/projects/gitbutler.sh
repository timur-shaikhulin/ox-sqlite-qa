# A Git client for several branches at once; but.sqlite in each repository keeps its state (assignments, reviews, checks, branch metadata), with WAL and savepoints
REPO=gitbutlerapp/gitbutler
COMMIT=5c9a7591f7f04692c2a93cd628a9ec54e8253734
TOOLCHAIN=1.98
APT="libdbus-1-dev libssl-dev pkg-config cmake"
# The database layer and the crates closest to it
ARGS=(-p but-db -p but-briefs -p but-meta -p but-ctx -p but-evo)
prepare() {
  # The graphical clients are not tested, but cargo would fetch all of Zed for them.
  sed -i -E '/^    "crates\/(but-gpui|but-ui-gpui|but-tty|gitbutler-tauri)",/d' Cargo.toml
  rm -r crates/but-gpui crates/but-ui-gpui crates/but-tty crates/gitbutler-tauri
}
OLD_API=1
