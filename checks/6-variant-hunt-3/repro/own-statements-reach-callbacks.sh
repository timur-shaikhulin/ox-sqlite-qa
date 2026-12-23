#!/usr/bin/env bash
# ox-rusqlite: a backup, a blob close and PRAGMA busy_timeout run extra SQL that the trace and the authorizer of the program see; an authorizer that denies PRAGMAs makes the backup fail
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'backup_source_denies_pragma|backup_trace|blob_trace_second_connection|blob_authorizer_second_connection|pragma_busy_timeout_trace|pragma_busy_timeout_authorizer'
