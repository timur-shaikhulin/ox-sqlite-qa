#!/usr/bin/env bash
# The changeset of a session that has recorded nothing, asked for in a transaction, keeps a read lock
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'session_without_changes_(wal|journal)'
