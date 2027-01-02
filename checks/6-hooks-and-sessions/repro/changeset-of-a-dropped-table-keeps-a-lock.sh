#!/usr/bin/env bash
# The changeset of a session whose table was dropped, asked for again in a transaction, keeps a read lock
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'session_of_a_dropped_table'
