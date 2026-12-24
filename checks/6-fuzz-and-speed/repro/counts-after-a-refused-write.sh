#!/usr/bin/env bash
# changes() and total_changes() lose what was counted before a write that a schema changed by another connection made fail
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'counts_after_dropped_.*'
