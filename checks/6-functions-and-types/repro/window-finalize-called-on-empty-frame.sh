#!/usr/bin/env bash
# WindowAggregate::finalize is called with None when a partition's window frame never steps
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'win_empty_(start_and_end_frames|partition_and_filter)' 'fin:None'
