#!/usr/bin/env bash
# Each open database takes up to 4 GiB of address space: fork fails with ENOMEM, and some allocators and settings make the memory resident
exec bash "$(dirname "$0")/cases.sh" env 'default/spawn_with_(8|32)|alloc_counting/(open_1_memory|open_2_memory|cycle_10_memory|cycle_10_file)|perturb/(open_1_memory|cycle_3_memory)|mlockall_unlimited/open_1_memory|mlockall_limit_1G/open_1_memory|overcommit_2/open_(1|3|8)_memory|overcommit_2/spawn_with_3|overcommit_2/neighbor_6GB_beside_3|thp_always/rss_per_connection_500'
