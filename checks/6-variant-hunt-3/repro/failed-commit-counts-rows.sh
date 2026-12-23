#!/usr/bin/env bash
# ox-rusqlite: after a write that could not commit while another connection reads, changes() and total_changes() count its rows; a failed CREATE TABLE ends an open SELECT
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'changes_after_busy_insert|changes_after_busy_delete|changes_after_commit_hook_refuses_with_reader|changes_after_deferred_fk_with_reader|open_select_failed_ddl'
