#!/usr/bin/env bash
# Reading the rows of a query takes more than three times as long
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'time_rows_(integer|text)'
