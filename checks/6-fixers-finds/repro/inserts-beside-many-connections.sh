#!/usr/bin/env bash
# Inserts are more than three times as slow beside 3000 open connections (ox-sqlite#189)
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'time_inserts_beside_connections'
