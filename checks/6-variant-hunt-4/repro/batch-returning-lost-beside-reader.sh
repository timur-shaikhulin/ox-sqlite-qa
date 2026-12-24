#!/usr/bin/env bash
# ox-rusqlite: execute_batch with INSERT or UPDATE ... RETURNING returns Ok but the write is lost while another connection reads
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'batch_returning_waits_for_reader|batch_returning_then_insert_waits_for_reader|batch_returning_several_rows_waits_for_reader|finalize_leaked_returning_waits_for_reader'
