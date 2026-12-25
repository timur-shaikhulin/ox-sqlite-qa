# A hook that stops coding agents from running destructive commands; keeps its history of commands in SQLite (FTS5)
REPO=Dicklesworthstone/destructive_command_guard
COMMIT=1a0068d03bf26fde73e433574d8125fe1ae68238
TOOLCHAIN=nightly-2026-08-31
ARGS=(--lib --test history_integration --test history_legacy_compat --test history_full_flow
  --test repro_513_514_history_rows_and_analysis --test codex_hook_protocol --test cli_e2e)
# The history database's tests; the thousands of others judge command lines and open no database
FILTER='test(/history/) or test(/audit_e/) or binary(/^history_/) or binary(repro_513_514_history_rows_and_analysis)'
