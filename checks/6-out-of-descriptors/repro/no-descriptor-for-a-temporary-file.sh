#!/usr/bin/env bash
# No file descriptor left for a temporary file: "disk I/O error" instead of "unable to open database file"
exec bash "$(dirname "$0")/../repro.sh" rusqlite '(update|vacuum)_wal|vacuum_journal'
