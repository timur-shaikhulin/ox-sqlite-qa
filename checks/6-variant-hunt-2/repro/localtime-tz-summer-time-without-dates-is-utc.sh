#!/usr/bin/env bash
# localtime and utc silently use UTC when TZ names a summer time without its dates (CET-1CEST)
exec bash "$(dirname "$0")/../repro.sh" tz 'tz_posix_no_rule_(cet|nz|gb|au)'
