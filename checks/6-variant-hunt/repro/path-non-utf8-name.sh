#!/usr/bin/env bash
# Connection::path() returns a path to a file that does not exist when the file name is not UTF-8 (rusqlite returns None)
exec bash "$(dirname "$0")/cases.sh" os path_of_non_utf8_name
