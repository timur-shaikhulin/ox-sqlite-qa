#!/usr/bin/env bash
cat /proc/sys/kernel/core_pattern; ulimit -c
bash "$(dirname "$0")/probe.sh" speed_start.rs modern_sqlite; sort -k2 /tmp/speed.txt
