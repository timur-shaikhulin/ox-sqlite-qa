#!/usr/bin/env bash
# Backup copies a snapshot taken at Backup::new: it includes uncommitted rows, misses rows committed between steps, and turns a WAL database into a rollback-journal one
exec bash "$(dirname "$0")/cases.sh" state 'backup_source_in_write_transaction|backup_of_wal_database_journal_mode|backup\.(written_between_steps|source_in_write_txn|wal_source_copy_journal_mode|wal_source_copy_header_byte18)'
