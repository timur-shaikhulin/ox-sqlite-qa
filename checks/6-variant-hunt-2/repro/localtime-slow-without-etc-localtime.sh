#!/usr/bin/env bash
# localtime is about 28 times slower than in SQLite when /etc/localtime does not exist and TZ is not set
exec bash "$(dirname "$0")/../repro.sh" tz 'no_etc_localtime_speed'
