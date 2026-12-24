#!/usr/bin/env bash
# Calls of a program's function, collation, trace or progress handler: over 3 times as long as with SQLite
exec bash "$(dirname "$0")/../repro.sh" core 'time_function|time_collation|time_trace_rows|time_progress'
