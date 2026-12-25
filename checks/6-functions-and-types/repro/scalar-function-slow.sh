#!/usr/bin/env bash
# Calling a scalar user function over 1,800,000 rows takes 3.8 times as long as in rusqlite
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'time_scalar_fn'
