#!/usr/bin/env bash
# A shared database in memory opened by a name with vfs=unix (the default) is not the one without it
exec bash "$(dirname "$0")/../repro.sh" rusqlite '(open|beside)_vfs' 'no such table'
