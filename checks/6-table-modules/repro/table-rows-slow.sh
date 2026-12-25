#!/usr/bin/env bash
# A row of a virtual table (generate_series, rarray, csv, a program's own) takes more than three times as long
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'time_(series_(count|sum|where)|array_(sum|lengths)|csv_lengths|own_columns)'
