#!/usr/bin/env bash
# A backup of a file whose steps are inside a BEGIN begins again after every write of its own connection
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'step_in_begin_(journal|wal)'
