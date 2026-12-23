#!/usr/bin/env bash
# ox-rusqlite: each call of a collation_needed callback takes 0.6 ms on an empty database and 78 ms with 100 MB in memory (SQLite: 2 us), and under a memory limit its collation can be missing
exec bash "$(dirname "$0")/../repro.sh" memory 'collation_needed_empty_db_speed|collation_needed_100mb_db_speed|collation_needed_420mb_limit_1gib'
