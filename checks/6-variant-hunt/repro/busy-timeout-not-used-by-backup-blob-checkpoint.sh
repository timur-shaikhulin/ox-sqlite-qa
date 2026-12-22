#!/usr/bin/env bash
# ox-rusqlite: backup, blob_open and WAL checkpoint do not wait for the busy timeout
exec bash "$(dirname "$0")/cases.sh" os 'busy_wal_checkpoint_waits_for_reader|busy_blob_open_waits|busy_backup_(destination|source)_locked|wal_checkpoint_waits\.busy_column'
