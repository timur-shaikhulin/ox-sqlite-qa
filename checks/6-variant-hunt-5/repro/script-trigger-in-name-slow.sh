#!/usr/bin/env bash
# execute_batch of a script of 20,000 INSERTs into a table whose name contains "trigger" takes over 3 times as long as in rusqlite (rest of #131)
exec bash "$(dirname "$0")/../repro.sh" waits 'time_script_trigger_in_name'
