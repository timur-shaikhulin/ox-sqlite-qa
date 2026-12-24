#!/usr/bin/env bash
# A WAL database deleted and made anew while a connection to the old file is open (rtk's connection cache)
exec bash "$(dirname "$0")/probe.sh" replaced_wal_file.rs modern_sqlite
