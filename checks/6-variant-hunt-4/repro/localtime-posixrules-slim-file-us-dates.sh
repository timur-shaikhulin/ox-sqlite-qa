#!/usr/bin/env bash
# localtime and utc use the summer time dates of the United States when TZ gives none (CET-1CEST) and the file posixrules is in the slim form
exec bash "$(dirname "$0")/../repro.sh" core 'tz_moments_posixrules_slim_Europe_Berlin'
