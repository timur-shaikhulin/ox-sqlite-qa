#!/usr/bin/env bash
# Under a memory limit, a large statement that SQLite runs fails with "out of memory"
exec bash "$(dirname "$0")/cases.sh" env 'ulimit_v_1G/(blob|rows)_300MB|ulimit_v_2G/blob_700MB|ulimit_v_4G/blob_300MB_with_3_open|mlockall_limit_1G/blob_300MB|overcommit_2/blob_600MB_with_8_open'
