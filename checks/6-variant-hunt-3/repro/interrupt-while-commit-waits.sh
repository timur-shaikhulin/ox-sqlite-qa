#!/usr/bin/env bash
# ox-rusqlite: interrupt() while a COMMIT waits for a reader: the COMMIT is done but returns OperationInterrupted; BEGIN IMMEDIATE and a PRAGMA that wait fail too
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'interrupt_commit_wait|interrupt_begin_immediate_wait|interrupt_pragma_read_wait'
