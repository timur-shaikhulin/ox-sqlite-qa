#!/usr/bin/env bash
# changes() and total_changes() lose what was counted before a write that another connection's DROP TABLE made fail
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'counts_after_dropped_table.*'
