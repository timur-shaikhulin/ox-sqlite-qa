#!/usr/bin/env bash
# ox-rusqlite: a statement whose text contains "pragma" and "busy_timeout", even in a string or a comment, is run twice: its user functions are called two or three times
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'busy_timeout_pragma_events|busy_timeout_text_calls_function|busy_timeout_text_calls_function_with_handler|create_table_as_with_busy_timeout_text_waits_for_reader'
