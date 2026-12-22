#!/usr/bin/env bash
# ox-rusqlite: a write that waits for a reader is rolled back and run again: RETURNING repeats rows, user functions and hooks run many times, and new readers starve it
exec bash "$(dirname "$0")/../repro.sh" api 'returning_waits_for_reader|returning_busy_timeout_reader_stays|autocommit_write_waits_for_reader_runs_once|writer_not_starved_by_new_reader'
