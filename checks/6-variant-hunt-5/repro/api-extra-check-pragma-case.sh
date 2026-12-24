#!/usr/bin/env bash
# With the feature extra_check, pragma names in upper case are accepted; rusqlite refuses them
exec bash "$(dirname "$0")/../repro.sh" api 'extra_check_pragma_upper_case'
