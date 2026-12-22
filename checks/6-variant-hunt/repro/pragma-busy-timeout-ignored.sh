#!/usr/bin/env bash
# ox-rusqlite: PRAGMA busy_timeout reads 0, and setting it makes a contended write fail with SQLITE_BUSY
exec bash "$(dirname "$0")/cases.sh" os 'busy_timeout_default|busy_pragma_timeout_contended|busy_api_after_pragma_contended|busy_timeout_readback\.(default|after_busy_timeout_1234ms)|two_writers\.(delete|wal)_pragma'
