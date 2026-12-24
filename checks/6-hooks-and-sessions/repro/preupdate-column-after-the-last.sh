#!/usr/bin/env bash
# The pre-update hook's column after the last gives another error code
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'preupdate_column_after_the_last'
