#!/usr/bin/env bash
# ox-rusqlite: interrupt() does not stop a long write whose cache was full while another connection reads
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'interrupt_after_spill|interrupt_after_spill_in_transaction'
