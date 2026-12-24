# A line editor for terminals (readline in Rust); its history can be kept in SQLite (FTS4, triggers, backup, VACUUM)
REPO=kkawakam/rustyline
COMMIT=59c6fb069621a6cdd5d882a0943597563a9bda87
# (only the library's tests: tests/rexpect.rs drives a terminal with short
# time limits and opens no history in SQLite)
ARGS=(--features with-sqlite-history --lib)
