#!/usr/bin/env bash
# ox-rusqlite: execute_batch reads all rows of a query, where rusqlite stops at the first: more function calls, more pages freed, an error from a later row
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'batch_select_calls_function|batch_select_error_in_second_row|batch_incremental_vacuum'
