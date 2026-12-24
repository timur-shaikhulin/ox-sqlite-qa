#!/usr/bin/env bash
# With a pre-update hook that reads no values, a write takes more than three times as long
exec bash "$(dirname "$0")/../repro.sh" rusqlite 'time_preupdate_(update|insert|delete|update_large_unread)'
