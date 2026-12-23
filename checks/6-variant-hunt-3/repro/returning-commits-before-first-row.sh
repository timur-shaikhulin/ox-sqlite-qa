#!/usr/bin/env bash
# ox-rusqlite: INSERT ... RETURNING outside a transaction is committed before its first row is returned: other connections see it, and an interrupt between the rows does nothing
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'returning_state_after_first_row|interrupt_between_returning_rows'
