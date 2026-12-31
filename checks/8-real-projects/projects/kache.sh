# kache: build cache for Rust and C; the store's index and the planner's state are SQLite files in WAL mode
REPO=kunobi-ninja/kache
# the last commit before the store calls sqlite3_file_control on the raw handle
COMMIT=7ece32932e3f41174625d732cd2b22b89cedce75
TOOLCHAIN=1.100.0
ARGS=(-p kache-store -p kache-service)
OLD_API=1
