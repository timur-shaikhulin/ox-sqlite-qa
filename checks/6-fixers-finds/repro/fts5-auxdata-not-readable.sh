#!/usr/bin/env bash
# What an FTS5 function keeps with xSetAuxdata comes back as a handle that no method can read, and with bClear=1 it is not freed (ox-sqlite#161)
exec bash "$(dirname "$0")/../repro.sh" fts5 'auxdata_read_back|auxdata_freed_with_clear_1'
