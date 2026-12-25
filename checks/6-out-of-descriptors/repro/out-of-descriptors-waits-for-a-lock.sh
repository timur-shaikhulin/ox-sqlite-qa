#!/usr/bin/env bash
# A database opened when the process is out of file descriptors: "database is locked" or "locking protocol" after seconds instead of "unable to open database file" at once
exec bash "$(dirname "$0")/../repro.sh" rusqlite '(new|attach)_(journal|wal)' 'after seconds of waiting'
