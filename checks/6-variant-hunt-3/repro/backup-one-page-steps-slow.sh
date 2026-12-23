#!/usr/bin/env bash
# ox-rusqlite: a backup in steps of one page takes about 4.4 times as long as in rusqlite
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'time_backup_one_page_steps'
