#!/usr/bin/env bash
# A connection to a deleted database stops the writes to the new one of the same name (ox-sqlite#207)
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'deleted_and_made_again'
