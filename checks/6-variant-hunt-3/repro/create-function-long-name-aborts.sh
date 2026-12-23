#!/usr/bin/env bash
# sqlite3_create_function with a very long name aborts the process under a memory limit (SQLite: SQLITE_MISUSE)
exec bash "$(dirname "$0")/../repro.sh" api 'function_name_big'
