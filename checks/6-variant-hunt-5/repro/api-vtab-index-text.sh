#!/usr/bin/env bash
# A virtual table gets another index text in filter than with rusqlite: one that is not UTF-8 is lost, an empty one is Some, a NUL is cut out
exec bash "$(dirname "$0")/../repro.sh" api 'module_index_text_(not_utf8|empty|with_nul)'
