#!/usr/bin/env bash
# A rollback, or a statement that fails, between two steps ends a backup with "disk I/O error"
exec bash "$(dirname "$0")/../repro.sh" rusqlite '(rollback|constraint)_between_steps_(journal|wal)'
