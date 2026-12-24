#!/usr/bin/env bash
# rarray(?1) copies its values at each bind and each scan: over 3 times as long as in rusqlite
exec bash "$(dirname "$0")/../repro.sh" api 'time_long_array_scanned|time_long_array_bound'
