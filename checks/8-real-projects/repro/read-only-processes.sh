#!/usr/bin/env bash
# Processes that only read a database at the same time (imessage-exporter's tests)
exec bash "$(dirname "$0")/probe.sh" read_only_processes.rs modern_sqlite
