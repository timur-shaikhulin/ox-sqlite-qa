#!/usr/bin/env bash
# total_changes() counts the rows of a DROP TABLE that failed (ox-sqlite#188)
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'refused_drop_count_with_busy_handler'
