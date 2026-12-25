#!/usr/bin/env bash
# Connection::backup and restore of a database of 2 GiB or more fail with "out of memory"; a smaller one takes three times its size in memory
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'copy_(backup|restore)_2100|memory_(backup|restore)_500'
