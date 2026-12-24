#!/usr/bin/env bash
# A forked child keeps the locks of its dead parent: the restarted program, or the child itself, gets "database is locked"
exec bash "$(dirname "$0")/../repro.sh" files 'orphan_beside_next_process_delete|orphan_beside_next_process_wal|orphan_beside_hot_journal|daemon_opens_anew_delete|daemon_opens_anew_wal'
