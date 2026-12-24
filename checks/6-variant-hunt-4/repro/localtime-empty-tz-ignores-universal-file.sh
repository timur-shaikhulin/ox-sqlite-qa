#!/usr/bin/env bash
# localtime and utc do not read the zone file Universal when TZ is empty: 27 seconds away from SQLite with zone files that count leap seconds
exec bash "$(dirname "$0")/../repro.sh" core 'tz_moments_empty_tz_file_Universal_(has_leap_seconds|is_india)'
