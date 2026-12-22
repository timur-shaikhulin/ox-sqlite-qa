#!/usr/bin/env bash
# Opening and closing connections is about 7 to 9 times slower than in SQLite
exec bash "$(dirname "$0")/cases.sh" env 'default/cycle_3000_(memory|file)|thp_(always|madvise)/cycle_3000_memory'
