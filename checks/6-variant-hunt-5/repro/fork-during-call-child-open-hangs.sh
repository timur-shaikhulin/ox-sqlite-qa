#!/usr/bin/env bash
# ox-rusqlite: after a fork during another thread's query, opening the same file in the child never returns
exec bash "$(dirname "$0")/../repro.sh" files 'fork_beside_running_call_same_file'
