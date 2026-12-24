#!/usr/bin/env bash
# While VACUUM, BEGIN EXCLUSIVE, a backup, a restore or a checkpoint waits for a reader, others get in; beside overlapping readers it never gets its turn
exec bash "$(dirname "$0")/../repro.sh" waits 'threads_beside_readers_(begin_exclusive|vacuum|backup_into|restore_into)|keeps_(begin_exclusive|vacuum|journal_mode_wal|backup_into|restore_into|checkpoint_(full|restart|truncate|pragma))(_attached)?'
