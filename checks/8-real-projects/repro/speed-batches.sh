#!/usr/bin/env bash
bash "$(dirname "$0")/probe.sh" speed_batches.rs modern_sqlite; sort -k2 /tmp/speed.txt
