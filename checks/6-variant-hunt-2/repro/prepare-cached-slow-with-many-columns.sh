#!/usr/bin/env bash
# ox-rusqlite: prepare_cached and query_row on a row with 41 columns are about 9 times slower than in rusqlite
exec bash "$(dirname "$0")/../repro.sh" speed 'prepare_cached_wide'
