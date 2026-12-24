# A pool of rusqlite connections for async programs; its tests only select a value
REPO=deadpool-rs/deadpool
COMMIT=d136be10ac1b1b6f8ed7041497651f17b3ac5e9b
# (the repository has no workspace)
DIR=crates/deadpool-sqlite
ARGS=(--features serde,tracing)
