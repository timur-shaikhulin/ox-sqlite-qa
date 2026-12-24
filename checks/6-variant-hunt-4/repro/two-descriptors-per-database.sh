#!/usr/bin/env bash
# Each open database takes twice as many file descriptors as in SQLite: with a limit of 256, the 126th database fails with disk I/O error (3850), in WAL mode the 42nd
exec bash "$(dirname "$0")/../repro.sh" files 'descriptors_150_databases|descriptors_70_wal_databases|descriptors_run_out_open'
