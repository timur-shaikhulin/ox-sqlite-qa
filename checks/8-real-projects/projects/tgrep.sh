# A code search tool with a trigram index and a server; the catalog of the indexes shared by a repository's worktrees is in SQLite (WAL)
REPO=microsoft/tgrep
COMMIT=c29abaed8b4db560db7642f06156e996034defff
ARGS=(--workspace --features tgrep-cli/managed-test-hooks)
# The tests of the shared ("managed") storage; the others open no database.
# (actual_legacy_core_readers_... needs an old release of the program, built beside it)
FILTER='(test(/managed/) or binary(managed_lifecycle)) and not test(/actual_legacy_core_readers/)'
# (as in the project's own CI)
THREADS=2
