#!/usr/bin/env bash
# A statement that names a new table, column or index fails while another connection commits (ox-sqlite#206)
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'new_(table|column|index)_while_locked'
