#!/usr/bin/env bash
# A backup from a database without pages, whose page size was set, forgets that page size
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'empty_to_(memory|wal|same)'
