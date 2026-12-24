#!/usr/bin/env bash
# ox-rusqlite: a busy timeout set by an automatic extension stays; rusqlite sets 5000 ms after the extensions have run
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'auto_extension_hooks'
