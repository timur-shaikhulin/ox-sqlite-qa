# Codewhale: coding agent for the terminal; sessions and long-term memory (FTS5) are in SQLite
REPO=codewhale-hq/Codewhale
COMMIT=fa58dbc148ce8bd8a88aa304790739492f121b03
TOOLCHAIN=1.100.0
ARGS=(-p codewhale-state -p codewhale-memory)
ENVIRONMENT=(RUST_MIN_STACK=16777216)      # as in its CI
