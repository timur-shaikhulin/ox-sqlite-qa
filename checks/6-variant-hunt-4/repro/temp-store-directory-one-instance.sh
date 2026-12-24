#!/usr/bin/env bash
# ox-rusqlite: PRAGMA temp_store_directory holds for one database file only, not for the process
exec bash "$(dirname "$0")/../repro.sh" files 'temp_store_directory_of_other_connection'
