#!/usr/bin/env bash
# A generic function around create_aggregate_function does not compile (ox-sqlite#209)
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'compile_generic_aggregate'
