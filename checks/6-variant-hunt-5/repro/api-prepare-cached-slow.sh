#!/usr/bin/env bash
# prepare_cached with 5000 statements in the cache takes over 3 times as long as in rusqlite
exec bash "$(dirname "$0")/../repro.sh" api 'time_long_prepare_cached'
