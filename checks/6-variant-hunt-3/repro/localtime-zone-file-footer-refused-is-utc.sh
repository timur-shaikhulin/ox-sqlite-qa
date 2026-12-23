#!/usr/bin/env bash
# localtime and utc silently use UTC when the footer of the time zone file is not as expected (a file made with zic -r, a missing last newline)
exec bash "$(dirname "$0")/../repro.sh" files 'tz_file_range_from_2023|tz_file_footer_without_newline|tz_file_footer_one_date|tz_file_footer_of_another_zone'
