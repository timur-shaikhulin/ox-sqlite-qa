#!/usr/bin/env bash
# After a refused step, a backup or restore does not wait for a busy timeout that is set anew
exec bash "$(dirname "$0")/../repro.sh" waits 'refused_(backup_destination|restore|backup_source)(_attached)?'
