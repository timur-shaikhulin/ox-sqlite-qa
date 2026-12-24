#!/usr/bin/env bash
# A process that may only read a WAL database in use by another one gets disk I/O error (5386), not "database is locked"
exec bash "$(dirname "$0")/../repro.sh" files 'wal_reader_files_not_writable_other_process|wal_reader_readonly_shm_other_process'
