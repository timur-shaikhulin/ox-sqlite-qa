#!/usr/bin/env bash
# A WAL database cannot be read through a read-only open or the unix VFS: disk I/O error (5386)
exec bash "$(dirname "$0")/cases.sh" os 'shell_wal_(readonly_flag|uri_mode_ro|mode_444)|control_original_on_unix_excl|ro_wal_uri_mode_ro|wal_database_without_write_permission'
