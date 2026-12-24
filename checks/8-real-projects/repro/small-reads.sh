#!/usr/bin/env bash
# Many small reads by connections that give the file back after each (read-only, or with the VFS unix)
exec bash "$(dirname "$0")/probe.sh" small_reads.rs modern_sqlite
