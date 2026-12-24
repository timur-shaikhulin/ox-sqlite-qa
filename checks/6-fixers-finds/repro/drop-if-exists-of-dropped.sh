#!/usr/bin/env bash
# DROP TABLE IF EXISTS of a table that is gone already waits for a reader and fails (ox-sqlite#208)
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'drop_of_dropped_beside_reader'
