#!/usr/bin/env bash
# A folder with an open database is copied (tests of reedline, agent-of-empires, tgrep)
exec bash "$(dirname "$0")/probe.sh" copy_folder_in_use.rs modern_sqlite
