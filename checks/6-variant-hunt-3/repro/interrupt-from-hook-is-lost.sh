#!/usr/bin/env bash
# ox-rusqlite: interrupt() called in the update hook or the trace callback does not stop a short statement
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'interrupt_from_update_hook|interrupt_from_trace'
