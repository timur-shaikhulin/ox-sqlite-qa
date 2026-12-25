#!/usr/bin/env bash
# ox-rusqlite on Linux: opening a database with a whole-second mtime within 2 seconds of a crash leaves SQLITE_BUSY when busy_timeout is 0
exec bash "$(dirname "$0")/../repro.sh" linux 'fld_mtime_zero_nsec_recent_hot_journal_zero_busy' 'r=err(5)'
