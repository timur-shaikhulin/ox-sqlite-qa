#!/usr/bin/env bash
bash "$(dirname "$0")/probe.sh" speed_in.rs modern_sqlite; cat /tmp/speed.txt
