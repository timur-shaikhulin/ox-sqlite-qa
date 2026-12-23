#!/usr/bin/env bash
# ox-rusqlite: a write is run twice when another connection holds its lock through locking_mode=EXCLUSIVE
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'exclusive_locking_reader_write_runs_once'
