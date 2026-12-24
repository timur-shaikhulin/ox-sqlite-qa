#!/usr/bin/env bash
# An SQL function that does not read its large argument takes over 3 times as long as in rusqlite
exec bash "$(dirname "$0")/../repro.sh" api 'time_long_function_ignores_argument'
