#!/usr/bin/env bash
# execute() and changes() give 1 after five rows were written to a full-text table (ox-sqlite#186)
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'fts_count_beside_reader|fts_count_with_busy_handler'
