#!/usr/bin/env bash
# ox-rusqlite: prepare() of three statements says "Multiple statements provided" where rusqlite gives the error of the third
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'prepare_tail_two_more'
