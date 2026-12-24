#!/usr/bin/env bash
bash "$(dirname "$0")/probe.sh" speed_cte.rs modern_sqlite; cat /tmp/speed.txt
