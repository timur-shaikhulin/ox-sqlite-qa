#!/usr/bin/env bash
# After fork, a child that opens the database anew can write during the parent's write transaction, whose COMMIT then fails with 5898
exec bash "$(dirname "$0")/../repro.sh" files 'fork_child_opens_anew'
