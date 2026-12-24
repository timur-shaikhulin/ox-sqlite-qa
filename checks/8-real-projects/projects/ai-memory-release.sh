# ai-memory: long-term memory server for coding agents; all of it is in SQLite (FTS5, migrations with refinery, backup, authorizer)
REPO=akitaonrails/ai-memory
COMMIT=6e63c5121c80d30afba8d6e14ce76e6a942fa5c8
TOOLCHAIN=1.95.0
# the crates that work on the store; not the command line, whose 3500 tests hardly use it.
# The project's default filter skips the slow tests, its CI runs them.
ARGS=(-p ai-memory-store -p ai-memory-wiki -p ai-memory-mcp -p ai-memory-consolidate -p ai-memory-hooks -p ai-memory-web --ignore-default-filter)
ARGS=(-p ai-memory-store --ignore-default-filter --cargo-profile release)
FILTER='test(cjk_backfill_work_grows) or test(page_window_backfill_keeps_wal) or test(/^migrations::/) or test(/^ops::tests::.*backfill/)'
