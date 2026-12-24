#!/usr/bin/env bash
# localtime takes more than three times as long
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'time_localtime'
