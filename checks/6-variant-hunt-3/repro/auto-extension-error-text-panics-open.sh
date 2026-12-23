#!/usr/bin/env bash
# sqlite3_open panics and the Library stops when an auto-extension returns an error text that does not fit the heap limit
exec bash "$(dirname "$0")/../repro.sh" api 'autoext_error_text_over_heap_limit'
