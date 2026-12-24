#!/usr/bin/env bash
# A connection dropped in a callback keeps its read lock until the running write is over, so the write is refused
exec bash "$(dirname "$0")/../repro.sh" waits 'drop_reader_in_(function|update_hook|apply_filter|function_wait)'
