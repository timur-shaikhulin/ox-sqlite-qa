#!/usr/bin/env bash
# A statement that waits for a lock after its first row starts again: a SELECT gives row 1 twice, an INSERT or UPDATE stores the second run's values
exec bash "$(dirname "$0")/../repro.sh" waits 'mid_(rows|rows_in_transaction|rows_with_function|insert_select|insert_select_in_transaction|update|create_table_as)'
