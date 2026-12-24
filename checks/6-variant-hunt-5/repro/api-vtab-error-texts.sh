#!/usr/bin/env bash
# Errors of a virtual table written in Rust: an empty text or one with a NUL, too big, out of memory and rhs_value out of range arrive with another message than with rusqlite
exec bash "$(dirname "$0")/../repro.sh" api 'module_(connect|plan|open|filter|next|rowid|write)_empty|module_(plan|open|filter|next|write)_nul|module_column_(toobig|nomem)|module_rhs_out_of_range'
