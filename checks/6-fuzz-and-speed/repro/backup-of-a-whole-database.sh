#!/usr/bin/env bash
# A backup of a database of 150 to 200 MB in one step takes more than three times as long
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'time_backup_.*'
