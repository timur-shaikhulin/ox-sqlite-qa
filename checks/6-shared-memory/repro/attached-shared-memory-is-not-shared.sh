#!/usr/bin/env bash
# ATTACH of a shared database in memory: each connection gets an empty one of its own, without an error
exec bash "$(dirname "$0")/../repro.sh" rusqlite '(attach|opened|attached)_(same|order|spelled)' 'no such table'
