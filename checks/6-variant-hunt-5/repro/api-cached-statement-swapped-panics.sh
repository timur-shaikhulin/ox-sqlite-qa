#!/usr/bin/env bash
# A CachedStatement whose statement was replaced by a plain one panics when it is dropped; with rusqlite nothing happens
exec bash "$(dirname "$0")/../repro.sh" api 'cached_statement_swapped'
