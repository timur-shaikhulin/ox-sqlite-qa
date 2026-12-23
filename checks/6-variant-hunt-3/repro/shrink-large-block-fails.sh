#!/usr/bin/env bash
# sqlite3_realloc64 to a smaller size fails when two large blocks nearly fill the instance's 4 GiB
exec bash "$(dirname "$0")/../repro.sh" memory 'shrink_large_block_near_4gib'
