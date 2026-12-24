#!/usr/bin/env bash
# With unlock_notify, blob_open and table_exists wait for a shared cache lock and hang if one thread does both; rusqlite gives the error
exec bash "$(dirname "$0")/../repro.sh" waits 'unlock_(blob_open|fresh_table_exists)(_released)?'
