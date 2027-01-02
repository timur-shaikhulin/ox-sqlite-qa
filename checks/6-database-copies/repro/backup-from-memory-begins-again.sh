#!/usr/bin/env bash
# A backup from memory begins again after a write that changed nothing
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'write_between_steps'
