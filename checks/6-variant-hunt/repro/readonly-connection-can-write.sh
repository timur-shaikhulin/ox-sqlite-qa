#!/usr/bin/env bash
# A connection opened with SQLITE_OPEN_READ_ONLY can write the database file, yet refuses temp tables, VACUUM INTO and BEGIN IMMEDIATE
exec bash "$(dirname "$0")/cases.sh" os 'ro_query_only_value|ro_create_temp_table|ro_vacuum_into|ro_journal_mode_wal|ro_backup_into_read_only|ro_hot_journal|read_only\.(query_only_readback|temp_table|temp_rows|begin_immediate|journal_mode_wal|file_header_byte18)'
