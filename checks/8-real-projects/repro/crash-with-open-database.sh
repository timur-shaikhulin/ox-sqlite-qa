#!/usr/bin/env bash
# A process that crashes with an open database (iii's test aborts a child process).
# Core dumps must go to a program, as on Ubuntu's runner: /proc/sys/kernel/core_pattern starts with "|"
grep -q '^|' /proc/sys/kernel/core_pattern || { echo "broken: core dumps do not go to a program here"; exit 2; }
exec bash "$(dirname "$0")/probe.sh" crash_with_open_database.rs modern_sqlite
