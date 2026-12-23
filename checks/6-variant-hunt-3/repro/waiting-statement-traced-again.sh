#!/usr/bin/env bash
# ox-rusqlite: a statement that waits for a lock is not traced once, and does not count as one run
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'trace_waiting_select|trace_waiting_begin_immediate|trace_waiting_insert|status_run_waiting_insert'
