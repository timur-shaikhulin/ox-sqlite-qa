#!/usr/bin/env bash
# Opening a connection under a memory limit aborts the whole process
exec bash "$(dirname "$0")/cases.sh" env 'ulimit_v_128M/open_(2|10|40)_memory|ulimit_v_128M/open_40_(one_file|files)|ulimit_v_1G/open_(10|40)_memory|ulimit_v_1G/open_40_files|ulimit_v_(4G|16G)/open_40_(memory|files)|ulimit_v_4G/threads_8x50|mlockall_limit_1G/open_20_memory|overcommit_2/open_64_(memory|files)|many@4194304'
