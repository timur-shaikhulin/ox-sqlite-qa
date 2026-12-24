#!/usr/bin/env bash
# ox-rusqlite: a backup of a database with a malformed schema fails with DatabaseCorrupt and copies nothing
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'backup_malformed_schema'
