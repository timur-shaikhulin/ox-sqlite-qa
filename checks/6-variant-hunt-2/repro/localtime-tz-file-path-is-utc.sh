#!/usr/bin/env bash
# localtime and utc silently use UTC when TZ is the path of a time zone file
exec bash "$(dirname "$0")/../repro.sh" tz 'tz_path|tz_colon_path|tz_colon_path_outside_zoneinfo'
