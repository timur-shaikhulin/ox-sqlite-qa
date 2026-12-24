# Schema migrations for rusqlite programs
REPO=cljoly/rusqlite_migration
COMMIT=5064861787f6f0d8123561eb8af94a03edbaf6d8
# (not examples/async: its dependency tokio-rusqlite-new does not compile with
# ox-rusqlite, see repro/name-to-owned.sh)
ARGS=(--workspace --all-features --exclude rusqlite_migration_benches --exclude example-async)
