#!/usr/bin/env bash
# sqlite3_create_collation_v2 that fails never drops its closure
exec bash "$(dirname "$0")/../repro.sh" api 'collation_v2_bad_encoding|collation_v2_busy'
