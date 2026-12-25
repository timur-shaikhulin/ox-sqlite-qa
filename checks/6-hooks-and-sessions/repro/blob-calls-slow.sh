#!/usr/bin/env bash
# The calls of an open blob (reopen; reads and writes of 8 bytes) take more than three times as long
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'time_blob_(reopen|reopen_read_only|read_8|write_8)'
