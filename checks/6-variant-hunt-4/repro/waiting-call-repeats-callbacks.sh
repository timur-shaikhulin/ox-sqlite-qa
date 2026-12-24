#!/usr/bin/env bash
# ox-rusqlite: while a statement waits for a lock, a virtual table's sync, the authorizer, the progress handler and the ROW trace event are called again for each try
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'vtab_(commit|autocommit|returning)_waits_for_reader|authorizer_table_info_waiting|checkpoint_pragma_events_waiting|steps_waiting_for_writer'
