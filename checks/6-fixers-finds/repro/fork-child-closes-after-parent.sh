#!/usr/bin/env bash
# A forked child that closes its copy of a connection undoes commits or damages the database (ox-sqlite#211)
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'child_(closes_after_parents_end|closes_after_others_commits|closes_after_parents_many_commits|writes_after_parents_many_commits)'
