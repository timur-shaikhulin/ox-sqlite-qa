#!/usr/bin/env bash
# With SQLITE_CONFIG_SINGLETHREAD, a Library does not see commits that another Library made to the same WAL file: SELECT returns old rows and an INSERT is refused with SQLITE_BUSY
exec bash "$(dirname "$0")/../repro.sh" shm 'api_single_(second_reader|second_writer|checkpoints)'
