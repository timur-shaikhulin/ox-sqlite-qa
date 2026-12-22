#!/usr/bin/env bash
# ox-rusqlite: a file cannot be one connection's main database and another's attached database (SQLITE_BUSY)
exec bash "$(dirname "$0")/cases.sh" os 'attach_file_open_in_another_connection|open_file_attached_by_another_connection'
