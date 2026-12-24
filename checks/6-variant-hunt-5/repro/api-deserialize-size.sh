#!/usr/bin/env bash
# deserialize_read_exact with size 0 succeeds and empties the database; rusqlite returns SQLITE_NOMEM and keeps it
exec bash "$(dirname "$0")/../repro.sh" api 'deserialize_empty_reader|deserialize_size_not_allocatable'
