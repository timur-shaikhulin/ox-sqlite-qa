#!/usr/bin/env bash
# After sqlite3_close_v2 with an open statement, blob or backup, the closures of the connection are never dropped
exec bash "$(dirname "$0")/../repro.sh" api 'zombie_function|zombie_collation|zombie_hooks|zombie_by_blob_close|zombie_by_backup_finish'
