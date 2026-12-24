#!/usr/bin/env bash
# Programs written for rusqlite 0.44 do not compile with ox-rusqlite: ToSql, the virtual table traits, conversions of errors and other items are different
exec bash "$(dirname "$0")/../repro.sh" api 'compile_.*|pragma_values_not_supported'
