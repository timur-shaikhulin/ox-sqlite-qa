#!/usr/bin/env bash
# ox-rusqlite: get_interrupt_handle() removes the progress handler that an automatic extension has set
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'auto_extension_progress_then_interrupt_handle'
