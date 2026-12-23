#!/usr/bin/env bash
# ox-rusqlite: an error of Connection::open has no extended code: 14 for a symbolic link refused by SQLITE_OPEN_NOFOLLOW (rusqlite: 1550)
exec bash "$(dirname "$0")/../repro.sh" files 'symlink_nofollow_flag'
