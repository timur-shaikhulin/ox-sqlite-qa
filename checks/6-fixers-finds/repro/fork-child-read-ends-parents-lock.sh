#!/usr/bin/env bash
# A forked child that reads by its copy of a connection takes the parent's lock away (ox-sqlite#213)
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'child_reads_in_parents_transaction'
