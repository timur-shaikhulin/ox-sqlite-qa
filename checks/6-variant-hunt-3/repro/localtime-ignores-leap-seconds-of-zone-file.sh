#!/usr/bin/env bash
# localtime and utc ignore the leap seconds of a time zone file (right/Europe/Berlin): 27 seconds away from SQLite
exec bash "$(dirname "$0")/../repro.sh" files 'tz_file_leap_seconds|tz_file_leap_seconds_utc'
