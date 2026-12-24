#!/usr/bin/env bash
# xPhraseNext and xPhraseNextColumn give wrong positions from the second hit on (ox-sqlite#205)
exec bash "$(dirname "$0")/../repro.sh" fts5 'phrase_next|phrase_next_column_detail_column'
