#!/usr/bin/env bash
# Each connection that attaches the same WAL database needs 3 file descriptors, where SQLite needs 2
exec bash "$(dirname "$0")/../repro.sh" files 'descriptors_attached_wal_many'
