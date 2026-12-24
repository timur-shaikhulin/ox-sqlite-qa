#!/usr/bin/env bash
# A trigger's RAISE(ABORT) comes back as "database is locked" after the whole busy timeout (ox-sqlite#187)
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'raise_abort_beside_reader'
