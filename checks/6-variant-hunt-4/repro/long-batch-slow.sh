#!/usr/bin/env bash
# ox-rusqlite: execute_batch of a script of 20,000 or more short statements takes 3 to 8 times as long as in rusqlite
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'time_long_batch|time_long_batch_50000'
