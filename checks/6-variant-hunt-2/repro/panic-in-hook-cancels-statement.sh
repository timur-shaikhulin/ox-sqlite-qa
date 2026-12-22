#!/usr/bin/env bash
# ox-rusqlite: a panic in a commit hook rolls the commit back, and a panic in a progress handler interrupts the query (rusqlite goes on)
exec bash "$(dirname "$0")/../repro.sh" api 'commit_hook_panics|progress_handler_panics'
