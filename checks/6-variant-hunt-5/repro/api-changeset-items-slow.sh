#!/usr/bin/env bash
# Going through a changeset's changes takes over 3 times as long as in rusqlite
exec bash "$(dirname "$0")/../repro.sh" api 'time_long_changeset_items'
