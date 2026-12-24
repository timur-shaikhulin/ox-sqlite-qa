#!/usr/bin/env bash
# Opening WAL databases read-only gets slower with each one whose log was left behind: over 3 times slower after 5000 of them
exec bash "$(dirname "$0")/../repro.sh" files 'time_open_after_many_left_logs'
