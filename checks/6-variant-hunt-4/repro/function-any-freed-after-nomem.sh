#!/usr/bin/env bash
# a function registered with SQLITE_ANY while memory runs out: the call fails with SQLITE_NOMEM, and the next query that uses the name panics
exec bash "$(dirname "$0")/../repro.sh" core 'nomem_function_any|nomem_function16_any|nomem_function_any_over_utf8|nomem_rtree_geometry'
