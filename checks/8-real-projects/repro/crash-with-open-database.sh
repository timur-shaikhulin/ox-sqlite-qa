#!/usr/bin/env bash
# A process that crashes with an open database (iii's test aborts a child process).
# Needs a system whose core dumps go to systemd-coredump, as on GitHub's runner
grep -q '^|.*systemd-coredump' /proc/sys/kernel/core_pattern || { echo "broken: core dumps do not go to systemd-coredump here"; exit 2; }
ulimit -c unlimited
exec bash "$(dirname "$0")/probe.sh" crash_with_open_database.rs modern_sqlite
